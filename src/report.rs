use std::fmt::Write;

use crate::ast::{Diagnostic, Tree};

/// Renders every diagnostic of `tree` in the style of rustc, with the source line and a caret
/// under the reported text. `path` names the source file in each location.
///
/// ## Example
/// ```text
/// error: Expected `;`, but found `let`
///  --> input.skank:2:1
///   |
/// 2 | let b = 2;
///   | ^^^
/// ```
pub fn render(tree: &Tree<'_>, path: &str) -> String {
    let mut output = String::new();
    for (index, diagnostic) in tree.diagnostics.iter().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        render_diagnostic(&mut output, tree.source(), path, diagnostic);
    }
    output
}

fn render_diagnostic(output: &mut String, source: &str, path: &str, diagnostic: &Diagnostic) {
    let start = diagnostic.span.start as usize;
    let line_start = source[..start].rfind('\n').map_or(0, |index| index + 1);
    let line_end = source[start..]
        .find('\n')
        .map_or(source.len(), |index| start + index);
    let line = source[line_start..line_end]
        .strip_suffix('\r')
        .unwrap_or(&source[line_start..line_end]);

    let line_number = source[..start].matches('\n').count() + 1;
    // Columns count characters, so a multi-byte character is one column.
    let column = source[line_start..start].chars().count() + 1;

    // The caret covers the span's part of this line, and at least one column so that an empty
    // span, such as the end of the file, still gets one.
    let underline_end = (diagnostic.span.end as usize)
        .min(line_start + line.len())
        .max(start);
    let caret_count = source[start..underline_end].chars().count().max(1);
    // Tabs are kept in the padding so the caret lines up however wide the terminal draws them.
    let padding: String = source[line_start..start]
        .chars()
        .map(|character| if character == '\t' { '\t' } else { ' ' })
        .collect();

    let gutter = " ".repeat(line_number.to_string().len());
    let _ = writeln!(output, "error: {}", diagnostic.message);
    let _ = writeln!(output, "{gutter}--> {path}:{line_number}:{column}");
    let _ = writeln!(output, "{gutter} |");
    if line.is_empty() {
        let _ = writeln!(output, "{line_number} |");
    } else {
        let _ = writeln!(output, "{line_number} | {line}");
    }
    let _ = writeln!(output, "{gutter} | {padding}{}", "^".repeat(caret_count));
    if let Some(help) = diagnostic.help {
        let _ = writeln!(output, "{gutter} = help: {help}");
    }
}
