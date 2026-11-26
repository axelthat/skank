use std::fs;
use std::path::Path;
use std::process::ExitCode;

use skank::analyzer::analyze;
use skank::codegen::{Target, generate};
use skank::parser::parse;
use skank::report;

const USAGE: &str = "usage: skank <input.skank> <output-directory>";

/// Compiles one skank file into a program for every target. Errors in the source are printed
/// to stderr and nothing is written. Exits with 0 on success, 1 when the source has errors,
/// and 2 when the compiler itself cannot run, such as for an unreadable file.
fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().collect();
    let [_, input, output_directory] = arguments.as_slice() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };

    let source = match fs::read_to_string(input) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("error: cannot read `{input}`: {error}");
            return ExitCode::from(2);
        }
    };
    // Spans store u32 offsets.
    if source.len() > u32::MAX as usize {
        eprintln!("error: `{input}` is larger than 4 GiB");
        return ExitCode::from(2);
    }

    let mut tree = parse(&source);
    let semantic = analyze(&mut tree);
    if !tree.diagnostics.is_empty() {
        eprint!("{}", report::render(&tree, input));
        return ExitCode::FAILURE;
    }

    let output_directory = Path::new(output_directory);
    if let Err(error) = fs::create_dir_all(output_directory) {
        eprintln!(
            "error: cannot create `{}`: {error}",
            output_directory.display()
        );
        return ExitCode::from(2);
    }
    for target in Target::ALL {
        let path = output_directory.join(target.file_name());
        if let Err(error) = fs::write(&path, generate(&tree, &semantic, target)) {
            eprintln!("error: cannot write `{}`: {error}", path.display());
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
