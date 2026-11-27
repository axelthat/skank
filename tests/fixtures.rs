//! End-to-end fixture tests through the whole pipeline.
//!
//! Each directory in `tests/fixtures` holds an `input.skank`. The skank binary compiles it, and
//! its stderr must match `stderr.txt`. When compilation succeeds, every target program is built
//! and run with its real toolchain, and the outputs must match `targets.stdout.txt` and
//! `targets.stderr.txt`, one section per target. A target's stderr section holds the build
//! output followed by the program's own stderr.
//!
//! Before any fixture runs, the Swift and Kotlin runtime libraries in `runtime/` are compiled
//! with the same toolchains, and every target program is linked against them. The TypeScript
//! runtime is never needed, because TypeScript programs call nothing from it.
//!
//! Fixtures run in parallel, and so do the three targets of each fixture. Pass a word after `--`
//! to run only the fixtures whose name contains it:
//!
//! ```text
//! cargo test --test fixtures -- redeclaration
//! ```

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use skank::codegen::Target;

const SKANK: &str = env!("CARGO_BIN_EXE_skank");

fn main() -> ExitCode {
    let filter = std::env::args()
        .skip(1)
        .find(|argument| !argument.starts_with('-'));

    let fixtures_directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut fixtures: Vec<PathBuf> = fs::read_dir(&fixtures_directory)
        .expect("tests/fixtures exists")
        .map(|entry| entry.expect("fixture entry is readable").path())
        .filter(|path| path.is_dir())
        .filter(|path| match &filter {
            Some(filter) => fixture_name(path).contains(filter.as_str()),
            None => true,
        })
        .collect();
    fixtures.sort();

    let runtime = Path::new(env!("CARGO_TARGET_TMPDIR")).join("runtime");
    if let Err(message) = build_runtime(&runtime) {
        println!("{message}");
        return ExitCode::FAILURE;
    }
    let runtime = runtime.as_path();

    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let workers = thread::available_parallelism()
        .map_or(1, |count| count.get())
        .min(fixtures.len().max(1));
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(fixture) = fixtures.get(index) else {
                        return;
                    };
                    let failures = run_fixture(fixture, runtime);
                    results
                        .lock()
                        .unwrap()
                        .push((fixture_name(fixture), failures));
                }
            });
        }
    });

    let mut results = results.into_inner().unwrap();
    results.sort_by(|left, right| left.0.cmp(&right.0));
    let mut failed = 0;
    for (name, failures) in &results {
        if failures.is_empty() {
            println!("fixture {name} ... ok");
        } else {
            failed += 1;
            println!("fixture {name} ... FAILED");
        }
    }
    for (name, failures) in &results {
        for failure in failures {
            println!("\n---- {name}: {failure}");
        }
    }

    println!(
        "\nfixtures: {} passed, {failed} failed",
        results.len() - failed
    );
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn fixture_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// Compiles the Swift runtime into a static library with its module, and the Kotlin runtime into
/// a jar, both in `directory`. Each is built from its sources with the toolchain that builds
/// the fixtures, so the output layout is the same on every platform.
fn build_runtime(directory: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(directory);
    fs::create_dir_all(directory).expect("runtime build directory can be created");
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("runtime");

    let swift_sources = sources.join("swift/Sources/skank");
    let mut swift_files: Vec<PathBuf> = fs::read_dir(&swift_sources)
        .expect("the Swift runtime sources exist")
        .map(|entry| entry.expect("runtime entry is readable").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "swift")
        })
        .collect();
    swift_files.sort();
    let mut swift: Vec<OsString> = [
        "swiftc",
        "-swift-version",
        "6",
        "-parse-as-library",
        "-module-name",
        "skank",
        "-emit-module",
        "-emit-module-path",
        "skank.swiftmodule",
        "-emit-library",
        "-static",
        "-o",
        "libskank.a",
    ]
    .map(OsString::from)
    .to_vec();
    swift.extend(swift_files.into_iter().map(PathBuf::into_os_string));

    let kotlin: Vec<OsString> = vec![
        "kotlinc".into(),
        sources.join("kotlin/src/main/kotlin").into_os_string(),
        "-d".into(),
        "skank.jar".into(),
    ];

    let results = thread::scope(|scope| {
        [swift, kotlin]
            .map(|command| scope.spawn(move || build(&command, directory)))
            .map(|handle| handle.join().unwrap())
    });
    results.into_iter().collect()
}

/// Runs a runtime build command in `directory`, and describes its output when it fails.
fn build(command: &[OsString], directory: &Path) -> Result<(), String> {
    let output = Command::new(&command[0])
        .args(&command[1..])
        .current_dir(directory)
        .output()
        .map_err(|error| format!("error: cannot run {:?}: {error}", command[0]))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "error: building the runtime with {:?} failed with {}\n{}{}",
        command[0],
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

/// Runs one fixture and returns a description of every expectation it failed.
fn run_fixture(fixture: &Path, runtime: &Path) -> Vec<String> {
    let mut failures = Vec::new();
    let work = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("fixtures")
        .join(fixture_name(fixture));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).expect("fixture work directory can be created");

    // The compiler runs inside the fixture directory so its errors name `input.skank`.
    let compile = Command::new(SKANK)
        .arg("input.skank")
        .arg(&work)
        .current_dir(fixture)
        .output()
        .expect("the skank binary runs");
    let stderr = String::from_utf8_lossy(&compile.stderr);
    compare(&mut failures, fixture, "stderr.txt", &stderr);

    match compile.status.code() {
        Some(0) => {}
        Some(1) => return failures,
        _ => {
            failures.push(format!("skank exited with {}", compile.status));
            return failures;
        }
    }

    let work = work.as_path();
    let outputs: Vec<(String, String)> = thread::scope(|scope| {
        let handles =
            Target::ALL.map(|target| scope.spawn(move || run_target(target, work, runtime)));
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    let stdout = sections(outputs.iter().map(|(stdout, _)| stdout.as_str()));
    let stderr = sections(outputs.iter().map(|(_, stderr)| stderr.as_str()));
    compare(&mut failures, fixture, "targets.stdout.txt", &stdout);
    compare(&mut failures, fixture, "targets.stderr.txt", &stderr);
    failures
}

/// Builds and runs the program for `target` in `directory`, linked against the runtime built in
/// `runtime`, and returns its stdout and stderr. The stderr starts with whatever the build
/// printed, because a clean build prints nothing.
///
/// skank accepts values and variables that are never used, which Swift and Kotlin warn about,
/// so those warnings are turned off. Kotlin can turn off only that warning, but Swift can only
/// turn off every warning. TypeScript does not warn about them unless asked to.
fn run_target(target: Target, directory: &Path, runtime: &Path) -> (String, String) {
    let words = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
    let (mut build, mut run) = match target {
        Target::Swift => (
            words(&[
                "swiftc",
                "-swift-version",
                "6",
                "-suppress-warnings",
                "main.swift",
                "-o",
                "main",
            ]),
            words(&["./main"]),
        ),
        Target::Kotlin => (
            words(&[
                "kotlinc",
                "-Xwarning-level=UNUSED_EXPRESSION:disabled",
                "Main.kt",
                "-include-runtime",
                "-d",
                "main.jar",
            ]),
            words(&["java", "-cp"]),
        ),
        Target::TypeScript => (
            words(&[
                "tsc", "--strict", "--target", "es2022", "--module", "es2022", "--outDir", "js",
                "main.ts",
            ]),
            words(&["node", "js/main.js"]),
        ),
    };
    match target {
        Target::Swift => {
            build.extend(
                words(&["-I", "-L"])
                    .into_iter()
                    .flat_map(|flag| [flag, runtime.as_os_str().to_owned()]),
            );
            build.push("-lskank".into());
        }
        Target::Kotlin => {
            let runtime_jar = runtime.join("skank.jar");
            build.extend(["-cp".into(), runtime_jar.clone().into_os_string()]);
            let class_path = std::env::join_paths([PathBuf::from("main.jar"), runtime_jar])
                .expect("the class path joins");
            run.extend([class_path, "MainKt".into()]);
        }
        Target::TypeScript => {}
    }

    let mut stderr = String::new();
    let built = match execute(&build, directory) {
        Ok(output) => output,
        Err(message) => return (String::new(), message),
    };
    // tsc reports its errors on stdout, so all build output counts as stderr.
    stderr.push_str(&String::from_utf8_lossy(&built.stdout));
    stderr.push_str(&String::from_utf8_lossy(&built.stderr));
    if !built.status.success() {
        stderr.push_str(&format!(
            "error: `{}` exited with {}\n",
            build[0].to_string_lossy(),
            built.status
        ));
        return (String::new(), stderr);
    }

    let ran = match execute(&run, directory) {
        Ok(output) => output,
        Err(message) => return (String::new(), stderr + &message),
    };
    stderr.push_str(&String::from_utf8_lossy(&ran.stderr));
    if !ran.status.success() {
        stderr.push_str(&format!(
            "error: `{}` exited with {}\n",
            run[0].to_string_lossy(),
            ran.status
        ));
    }
    (String::from_utf8_lossy(&ran.stdout).into_owned(), stderr)
}

/// Runs `command` in `directory`, or describes why it could not start, such as a toolchain
/// that is not installed.
fn execute(command: &[OsString], directory: &Path) -> Result<std::process::Output, String> {
    Command::new(&command[0])
        .args(&command[1..])
        .current_dir(directory)
        .output()
        .map_err(|error| {
            let program = command[0].to_string_lossy();
            format!("error: cannot run `{program}`: {error}\n")
        })
}

/// Joins one text per target under `=== <target> ===` headers, in fixture order.
fn sections<'a>(texts: impl Iterator<Item = &'a str>) -> String {
    let mut output = String::new();
    for (target, text) in Target::ALL.iter().zip(texts) {
        output.push_str(&format!("=== {} ===\n", target.name()));
        output.push_str(text);
        if !text.is_empty() && !text.ends_with('\n') {
            output.push('\n');
        }
    }
    output
}

fn compare(failures: &mut Vec<String>, fixture: &Path, file: &str, actual: &str) {
    let expected = match fs::read_to_string(fixture.join(file)) {
        Ok(expected) => expected,
        Err(error) => {
            failures.push(format!("cannot read {file}: {error}"));
            return;
        }
    };
    if expected != actual {
        failures.push(format!(
            "{file} differs\n--- expected\n{expected}--- actual\n{actual}--- end"
        ));
    }
}
