//! Reading the proficiencies that a sheet holds as text.

/// The written proficiencies, each as its words.
pub(super) fn parts(written: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    written
        .split([',', ';', '\n', '/', '&', '.'])
        .flat_map(|part| part.split(" and "))
        .map(words)
        .filter(|words| !words.is_empty())
}

/// The words of a name in lower case and in the singular.
pub(super) fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let word = word.to_lowercase();
            if let Some(stem) = word.strip_suffix("staves") {
                return format!("{stem}staff");
            }
            match word.strip_suffix('s') {
                Some(stem) if stem.len() > 2 && !stem.ends_with('s') => stem.to_owned(),
                _ => word,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_falls_into_its_proficiencies() {
        let parts: Vec<_> = parts("Light and medium armor, shields; quarterstaves").collect();

        assert_eq!(
            parts,
            [
                vec!["light"],
                vec!["medium", "armor"],
                vec!["shield"],
                vec!["quarterstaff"]
            ]
        );
    }
}
