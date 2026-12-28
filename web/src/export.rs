//! Saving a character as a PDF.

use localtt_protocol::LeftOutDto;

/// The file name for the PDF of the character called `name`.
///
/// Signs with a meaning in paths become dashes, so every system takes it.
#[must_use]
pub fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .take(100)
        .collect();
    let safe = safe.trim_matches([' ', '.']);
    if safe.is_empty() {
        "character.pdf".to_owned()
    } else {
        format!("{safe}.pdf")
    }
}

/// What a saved PDF does not contain, one line for each kind.
#[must_use]
pub fn left_out_lines(left_out: &LeftOutDto) -> Vec<String> {
    let LeftOutDto {
        files,
        companions,
        effects,
    } = left_out;
    [
        ("Files", files),
        ("Companions", companions),
        ("Effects that end at a time of the clock", effects),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .map(|(kind, names)| format!("{kind}: {}", names.join(", ")))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_makes_a_file_name() {
        for (name, file) in [
            ("Aria", "Aria.pdf"),
            ("Zoë of the Hill", "Zoë of the Hill.pdf"),
            ("A/B: \"C\"", "A-B- -C-.pdf"),
            ("..", "character.pdf"),
            ("", "character.pdf"),
            ("Borin Jr. ", "Borin Jr.pdf"),
        ] {
            assert_eq!(file_name(name), file);
        }
        assert_eq!(file_name(&"x".repeat(500)).len(), 104);
    }

    #[test]
    fn only_what_is_missing_is_listed() {
        assert!(left_out_lines(&LeftOutDto::default()).is_empty());
        let left_out = LeftOutDto {
            files: vec!["map.png".to_owned(), "oath.md".to_owned()],
            companions: Vec::new(),
            effects: vec!["Bless".to_owned()],
        };
        assert_eq!(
            left_out_lines(&left_out),
            [
                "Files: map.png, oath.md",
                "Effects that end at a time of the clock: Bless"
            ]
        );
    }
}
