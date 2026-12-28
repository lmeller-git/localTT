//! Packs the built character builder into one HTML file, which a browser can
//! open from disk.
//!
//! ```sh
//! cargo run --example single_file -- dist-builder page/index.html
//! ```

use std::{
    env,
    error::Error,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use flate2::{Compression, write::GzEncoder};

const TEMPLATE: &str = include_str!("single_file.html");

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args_os().skip(1).map(PathBuf::from);
    let (Some(dist), Some(page)) = (arguments.next(), arguments.next()) else {
        return Err("usage: single_file <folder built by trunk> <page to write>".into());
    };
    let text = pack(&dist)?;
    if let Some(folder) = page.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(&page, &text)?;
    println!("{}: {} KB", page.display(), text.len() / 1000);
    Ok(())
}

fn pack(dist: &Path) -> Result<String, Box<dyn Error>> {
    let style = fs::read_to_string(only(dist, "css")?)?;
    let glue = fs::read_to_string(only(dist, "js")?)?;
    let program = fs::read(only(dist, "wasm")?)?;
    let mut packed = GzEncoder::new(Vec::new(), Compression::best());
    packed.write_all(&program)?;
    let packed = BASE64_STANDARD.encode(packed.finish()?);
    let style = with_files(&style, |path| Ok(fs::read(dist.join(path))?))?;
    fill(&[
        ("/* style */", &style),
        ("/* glue */", &glue.replace("</script", "<\\/script")),
        ("<!-- program -->", &packed),
    ])
}

/// The template with each mark replaced by its text.
fn fill(parts: &[(&str, &str)]) -> Result<String, Box<dyn Error>> {
    let mut page = String::new();
    let mut rest = TEMPLATE;
    for (mark, text) in parts {
        let (before, after) = rest
            .split_once(mark)
            .ok_or_else(|| format!("the template has no {mark}"))?;
        page.push_str(before);
        page.push_str(text);
        rest = after;
    }
    page.push_str(rest);
    Ok(page)
}

/// The one file in `folder` with this extension.
fn only(folder: &Path, extension: &str) -> Result<PathBuf, Box<dyn Error>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|known| known == extension) {
            found.push(path);
        }
    }
    match found.pop() {
        Some(path) if found.is_empty() => Ok(path),
        Some(_) => Err(format!("{} has several .{extension} files", folder.display()).into()),
        None => Err(format!("{} has no .{extension} file", folder.display()).into()),
    }
}

/// Puts the files a stylesheet names by `url("/...")` into it.
fn with_files(
    style: &str,
    read: impl Fn(&str) -> Result<Vec<u8>, Box<dyn Error>>,
) -> Result<String, Box<dyn Error>> {
    let mut parts = style.split("url(\"/");
    let mut whole = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (path, rest) = part.split_once('"').ok_or("a url has no end")?;
        let kind = match path.rsplit_once('.') {
            Some((_, "woff2")) => "font/woff2",
            Some((_, "webp")) => "image/webp",
            Some((_, "svg")) => "image/svg+xml",
            _ => return Err(format!("{path} is of an unknown kind").into()),
        };
        let file = BASE64_STANDARD.encode(read(path)?);
        whole.push_str(&format!("url(\"data:{kind};base64,{file}\""));
        whole.push_str(rest);
    }
    Ok(whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_style_carries_its_files() {
        let style =
            "a { src: url(\"/fonts/a.woff2\") format(\"woff2\"); } b { c: url(\"/b.svg\") 2 }";

        let packed = with_files(style, |path| Ok(path.as_bytes()[..1].to_vec()));

        assert_eq!(
            packed.expect("both kinds are known"),
            "a { src: url(\"data:font/woff2;base64,Zg==\") format(\"woff2\"); } \
             b { c: url(\"data:image/svg+xml;base64,Yg==\") 2 }"
        );
        assert!(with_files("url(\"/a.exe\")", |_| Ok(Vec::new())).is_err());
    }

    #[test]
    fn the_template_has_a_place_for_every_part() {
        let page = fill(&[
            ("/* style */", "STYLE"),
            ("/* glue */", "GLUE"),
            ("<!-- program -->", "PROGRAM"),
        ])
        .expect("every mark is there");

        assert!(page.contains("<style>STYLE</style>"));
        assert!(page.contains(">PROGRAM</script>"));
        assert!(page.contains("GLUE"));
        assert!(fill(&[("no such mark", "")]).is_err());
    }
}
