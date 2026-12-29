//! HTML that some texts of a source have, as Markdown.

/// Turns the few elements that occur into Markdown; text without any stays as
/// it is.
pub(super) fn to_markdown(text: &str) -> String {
    if !text.contains("</") {
        return text.to_owned();
    }
    let mut written = String::with_capacity(text.len());
    // The cells of the row that is open, and whether they are heads.
    let mut row: Option<(Vec<String>, bool)> = None;
    let mut rest = text;
    while let Some((before, tag, after)) = next_element(rest) {
        put(&mut written, &mut row, before);
        match tag {
            "strong" | "/strong" => put(&mut written, &mut row, "**"),
            "em" | "/em" => put(&mut written, &mut row, "*"),
            "li" => open_line(&mut written, "- "),
            "h3" => open_block(&mut written, "### "),
            "h5" => open_block(&mut written, "##### "),
            "table" | "ul" | "blockquote" | "/h3" | "/h5" | "/ul" | "/table" => {
                open_block(&mut written, "");
            }
            "tr" => row = Some((Vec::new(), false)),
            "td" | "th" => {
                if let Some((cells, head)) = &mut row {
                    cells.push(String::new());
                    *head = tag == "th";
                }
            }
            "/tr" => {
                if let Some((cells, head)) = row.take() {
                    let cells: Vec<&str> = cells.iter().map(|cell| cell.trim()).collect();
                    open_line(&mut written, &format!("| {} |", cells.join(" | ")));
                    if head {
                        open_line(&mut written, &format!("|{}", "---|".repeat(cells.len())));
                    }
                }
            }
            _ => {}
        }
        rest = after;
    }
    put(&mut written, &mut None, rest);
    written.trim().to_owned()
}

/// The text before the next element, its name and what follows it.
fn next_element(text: &str) -> Option<(&str, &str, &str)> {
    let start = text.find('<')?;
    let end = start + text[start..].find('>')?;
    Some((&text[..start], &text[start + 1..end], &text[end + 1..]))
}

/// Adds text to the open cell, or else to the page. Line breaks between
/// elements mean nothing.
fn put(written: &mut String, row: &mut Option<(Vec<String>, bool)>, text: &str) {
    match row {
        Some((cells, _)) => {
            if let Some(cell) = cells.last_mut() {
                cell.push_str(&text.replace('\n', " "));
            }
        }
        None if text.trim().is_empty() => {}
        None if written.ends_with('\n') => written.push_str(text.trim_start_matches('\n')),
        None => written.push_str(text),
    }
}

fn open_line(written: &mut String, start: &str) {
    written.truncate(written.trim_end().len());
    let is_list = start.starts_with(['-', '|']);
    let goes_on = is_list
        && written
            .lines()
            .last()
            .is_some_and(|line| line.starts_with(['-', '|']));
    written.push_str(if goes_on { "\n" } else { "\n\n" });
    written.push_str(start);
}

fn open_block(written: &mut String, start: &str) {
    written.truncate(written.trim_end().len());
    written.push_str("\n\n");
    written.push_str(start);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_without_elements_stays_as_it_is() {
        assert_eq!(
            to_markdown("1 < 2 and\n\n**so on**\n"),
            "1 < 2 and\n\n**so on**\n"
        );
    }

    #[test]
    fn lists_heads_and_tables_become_markdown() {
        let text = "Pick one.\n<ul>\n<li><strong>Fire.</strong> It <em>burns</em>.</li>\n\
                    <li>Ice</li>\n</ul>\n<h5>Stages</h5>\n<table>\n<thead><tr>\n<th>Stage</th>\n\
                    <th>Effect</th>\n</tr></thead>\n<tbody>\n<tr>\n<td>1</td>\n\
                    <td>Hot,\nor <strong>very</strong> hot</td>\n</tr>\n</tbody>\n</table>\nThen rest.";

        assert_eq!(
            to_markdown(text),
            "Pick one.\n\n- **Fire.** It *burns*.\n- Ice\n\n##### Stages\n\n\
             | Stage | Effect |\n|---|---|\n| 1 | Hot, or **very** hot |\n\nThen rest."
        );
    }
}
