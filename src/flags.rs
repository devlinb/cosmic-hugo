// SPDX-License-Identifier: GPL-3.0

use std::{ffi::OsStr, path::PathBuf};

use crate::config::CedillaConfig;
use cosmic::cosmic_config;

/// Flags given to our COSMIC application to use in it's "init" function.
#[derive(Clone, Debug)]
pub struct Flags {
    pub config_handler: Option<cosmic_config::Config>,
    pub config: CedillaConfig,
    pub system_fonts: Vec<String>,
    pub open_with_file: Option<PathBuf>,
}

pub fn flags() -> Flags {
    let (config_handler, config) = (CedillaConfig::config_handler(), CedillaConfig::config());
    let system_fonts = load_system_fonts();
    let open_with_file = check_open_with_file();

    Flags {
        config_handler,
        config,
        system_fonts,
        open_with_file,
    }
}

fn check_open_with_file() -> Option<PathBuf> {
    let argument = std::env::args_os().nth(1)?;
    parse_open_with_file(&argument)
}

fn load_system_fonts() -> Vec<String> {
    let source = font_kit::source::SystemSource::new();
    let mut names = source.all_families().unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

fn parse_open_with_file(argument: &OsStr) -> Option<PathBuf> {
    let path = match argument
        .to_str()
        .filter(|value| value.starts_with("file://"))
    {
        Some(uri) => url::Url::parse(uri).ok()?.to_file_path().ok()?,
        None => PathBuf::from(argument),
    };

    is_markdown_file(&path).then_some(path)
}

fn is_markdown_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|ext| {
            ["md", "markdown"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::parse_open_with_file;
    use std::{ffi::OsStr, path::PathBuf};

    #[test]
    fn command_line_path_keeps_percent_escape_text_literal() {
        let argument = OsStr::new("/tmp/100%20-story.md");

        assert_eq!(
            parse_open_with_file(argument),
            Some(PathBuf::from("/tmp/100%20-story.md"))
        );
    }

    #[test]
    fn file_uri_is_converted_using_url_path_rules() {
        let argument = OsStr::new("file:///tmp/100%20-story-%E2%98%83.md");

        assert_eq!(
            parse_open_with_file(argument),
            Some(PathBuf::from("/tmp/100 -story-☃.md"))
        );
    }

    #[test]
    fn only_markdown_files_are_accepted() {
        assert_eq!(parse_open_with_file(OsStr::new("/tmp/image.png")), None);
        assert_eq!(
            parse_open_with_file(OsStr::new("/tmp/post.MARKDOWN")),
            Some("/tmp/post.MARKDOWN".into())
        );
    }
}
