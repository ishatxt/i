/// Formats I source code cleanly with 4-space indentation, trimmed trailing whitespace,
/// consistent operator spacing, and normalized blank lines.
pub fn format_source(source: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    let mut indent_stack: Vec<usize> = vec![0];
    let mut prev_blank = false;

    for raw in source.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed_end = line.trim_end();

        // Count leading whitespace (convert tabs to 4 spaces).
        let mut raw_indent = 0usize;
        let mut body_start = 0usize;
        for (idx, ch) in trimmed_end.char_indices() {
            match ch {
                ' ' => {
                    raw_indent += 1;
                    body_start = idx + 1;
                }
                '\t' => {
                    raw_indent += 4;
                    body_start = idx + 1;
                }
                _ => break,
            }
        }

        let body = trimmed_end[body_start..].trim();
        if body.is_empty() {
            if !prev_blank && !out_lines.is_empty() {
                out_lines.push(String::new());
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;

        // Track block nesting purely from original indentation levels.
        let top = *indent_stack.last().unwrap_or(&0);
        if raw_indent > top {
            indent_stack.push(raw_indent);
        } else if raw_indent < top {
            while indent_stack.len() > 1 && raw_indent < *indent_stack.last().unwrap_or(&0) {
                indent_stack.pop();
            }
        }
        let level = indent_stack.len().saturating_sub(1);
        let formatted_body = format_spacing(body);
        out_lines.push(format!("{}{formatted_body}", "    ".repeat(level)));
    }

    while out_lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        out_lines.pop();
    }

    let mut result = out_lines.join("\n");
    result.push('\n');
    result
}

/// Ensures clean spacing around commas and colons in declarations/headers without touching strings or comments.
fn format_spacing(line: &str) -> String {
    if line.starts_with('#') {
        return line.to_string();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() + 8);
    let mut i = 0usize;
    let mut in_str = false;

    while i < chars.len() {
        let ch = chars[i];
        if in_str {
            out.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if ch == '#' {
            // Preserve inline comments verbatim (ensure one space before '#' if preceded by code).
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            let rest: String = chars[i..].iter().collect();
            out.push_str(&rest);
            break;
        }
        if ch == '"' {
            in_str = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ',' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push(',');
            if i + 1 < chars.len() && chars[i + 1] != ' ' {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        if ch == ' ' {
            if !out.ends_with(' ') {
                out.push(' ');
            }
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }

    out.trim_end().to_string()
}
