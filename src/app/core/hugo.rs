// SPDX-License-Identifier: GPL-3.0

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

#[derive(Debug, Clone)]
pub struct Post {
    pub path: PathBuf,
    pub title: String,
    pub date: String,
    pub draft: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostFilter {
    All,
    Drafts,
    Published,
}

/// Parse the CSV emitted by `hugo list all` into Markdown posts in
/// `content/posts`. Paths in the result are canonical filesystem paths.
pub fn parse_posts(root: &Path, csv_output: &str) -> Result<Vec<Post>, String> {
    let root = root.canonicalize().map_err(|error| {
        format!(
            "cannot resolve Hugo project root {}: {error}",
            root.display()
        )
    })?;
    let posts_root = root.join("content/posts").canonicalize().map_err(|error| {
        format!(
            "cannot resolve posts directory {}: {error}",
            root.join("content/posts").display()
        )
    })?;
    if !posts_root.starts_with(&root) {
        return Err(format!(
            "posts directory {} resolves outside Hugo project {}",
            posts_root.display(),
            root.display()
        ));
    }

    let mut reader = csv::ReaderBuilder::new()
        .flexible(false)
        .from_reader(csv_output.as_bytes());
    let headers = reader
        .headers()
        .map_err(|error| format!("invalid Hugo list CSV header: {error}"))?
        .clone();
    let path_index = header_index(&headers, "path")?;
    let title_index = header_index(&headers, "title")?;
    let date_index = header_index(&headers, "date")?;
    let draft_index = headers.iter().position(|header| header == "draft");
    let section_index = headers.iter().position(|header| header == "section");

    let mut posts = Vec::new();
    for (row_index, row) in reader.records().enumerate() {
        let row =
            row.map_err(|error| format!("invalid Hugo list CSV row {}: {error}", row_index + 2))?;
        let section = section_index
            .and_then(|index| row.get(index))
            .unwrap_or_default();
        if section_index.is_some() && section != "posts" {
            continue;
        }

        let raw_path = required_field(&row, path_index, row_index, "path")?;
        let path = Path::new(raw_path);
        if path.extension().and_then(|extension| extension.to_str()) != Some("md") {
            continue;
        }

        let joined = if path.is_absolute() {
            path.to_path_buf()
        } else {
            root.join(path)
        };
        let canonical_path = joined.canonicalize().map_err(|error| {
            format!(
                "Hugo listed missing content file {}: {error}",
                joined.display()
            )
        })?;
        if !canonical_path.starts_with(&posts_root) {
            continue;
        }
        if !canonical_path.is_file() {
            continue;
        }

        let title = required_field(&row, title_index, row_index, "title")?.to_owned();
        let date = row.get(date_index).unwrap_or_default().to_owned();
        parse_date(&date).map_err(|error| {
            format!(
                "invalid date {date:?} for {} in Hugo list row {}: {error}",
                canonical_path.display(),
                row_index + 2
            )
        })?;
        let draft = match draft_index {
            Some(index) => {
                let value = row.get(index).unwrap_or_default();
                parse_bool(value).ok_or_else(|| {
                    format!(
                        "invalid draft value {value:?} for {} in Hugo list row {}",
                        canonical_path.display(),
                        row_index + 2
                    )
                })?
            }
            None => read_toml_draft(&canonical_path)?,
        };

        posts.push(Post {
            path: canonical_path,
            title,
            date,
            draft,
        });
    }
    Ok(posts)
}

/// Filter by title and draft state, then sort newest first with stable path ties.
pub fn filtered_posts(posts: &[Post], query: &str, filter: PostFilter) -> Vec<Post> {
    let query = query.to_lowercase();
    let mut filtered: Vec<Post> = posts
        .iter()
        .filter(|post| match filter {
            PostFilter::All => true,
            PostFilter::Drafts => post.draft,
            PostFilter::Published => !post.draft,
        })
        .filter(|post| post.title.to_lowercase().contains(&query))
        .cloned()
        .collect();
    filtered.sort_by(|left, right| {
        match (
            parse_date(&left.date).ok().flatten(),
            parse_date(&right.date).ok().flatten(),
        ) {
            (Some(left_date), Some(right_date)) => right_date.cmp(&left_date),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| left.path.cmp(&right.path))
    });
    filtered
}

fn parse_date(date: &str) -> Result<Option<jiff::Timestamp>, jiff::Error> {
    if date.is_empty() || date == "0001-01-01T00:00:00Z" {
        return Ok(None);
    }
    jiff::Timestamp::from_str(date).map(Some)
}

/// Validate the restricted slug accepted by the Hugo post-creation flow.
pub fn validate_slug(slug: &str) -> Result<(), String> {
    if slug.is_empty() {
        return Err("slug cannot be empty".to_owned());
    }
    if Path::new(slug).is_absolute()
        || Path::new(slug).components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("slug cannot be an absolute path or contain path traversal".to_owned());
    }
    if !slug
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err(
            "slug may contain only lowercase ASCII letters, digits, and hyphens".to_owned(),
        );
    }
    Ok(())
}

fn header_index(headers: &csv::StringRecord, name: &str) -> Result<usize, String> {
    headers
        .iter()
        .position(|header| header == name)
        .ok_or_else(|| format!("Hugo list CSV is missing required {name:?} column"))
}

fn required_field<'a>(
    row: &'a csv::StringRecord,
    index: usize,
    row_index: usize,
    name: &str,
) -> Result<&'a str, String> {
    row.get(index)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            format!(
                "Hugo list CSV row {} has an empty {name} field",
                row_index + 2
            )
        })
}

fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn read_toml_draft(path: &Path) -> Result<bool, String> {
    let source = fs::read_to_string(path)
        .map_err(|error| format!("cannot read front matter in {}: {error}", path.display()))?;
    let front_matter = toml_front_matter(&source)
        .map_err(|error| format!("invalid front matter in {}: {error}", path.display()))?;
    let metadata: toml::Value = front_matter
        .parse()
        .map_err(|error| format!("invalid TOML front matter in {}: {error}", path.display()))?;
    match metadata.get("draft") {
        None => Ok(false),
        Some(toml::Value::Boolean(value)) => Ok(*value),
        Some(value) => Err(format!(
            "invalid TOML draft value in {}: expected boolean, found {value}",
            path.display()
        )),
    }
}

fn toml_front_matter(source: &str) -> Result<&str, &'static str> {
    let source = source
        .strip_prefix("+++")
        .ok_or("expected TOML +++ front matter")?;
    let source = source
        .strip_prefix("\r\n")
        .or_else(|| source.strip_prefix('\n'))
        .ok_or("expected newline after opening +++ delimiter")?;
    let end = source
        .split_inclusive('\n')
        .scan(0, |offset, line| {
            let start = *offset;
            *offset += line.len();
            Some((start, line))
        })
        .find_map(|(start, line)| {
            let delimiter = line.trim_end_matches(['\r', '\n']);
            (delimiter == "+++").then_some(start)
        })
        .ok_or("missing closing +++ delimiter")?;
    Ok(&source[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Site(PathBuf);

    impl Site {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos();
            let root = std::env::temp_dir()
                .join(format!("cosmic-hugo-test-{}-{nonce}", std::process::id()));
            fs::create_dir_all(root.join("content/posts")).expect("create test site");
            Self(root)
        }

        fn write(&self, relative: &str, source: &str) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("parent path")).expect("create parent");
            fs::write(path, source).expect("write fixture");
        }

        fn root(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Site {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const TOML: &str = "+++\ntitle = \"fixture\"\ndraft = false\n+++\noriginal body\n";

    #[test]
    fn parses_quoted_titles_and_post_shapes_but_excludes_assets_and_other_sections() {
        let site = Site::new();
        site.write("content/posts/plain.md", TOML);
        site.write("content/posts/future.md", TOML);
        site.write("content/posts/bundle/index.md", TOML);
        site.write("content/posts/nested/named.md", TOML);
        site.write("content/posts/bundle/image.png", "image bytes");
        site.write("content/posts/notes.txt", "not markdown");
        site.write("content/pages/page.md", TOML);
        let csv = concat!(
            "path,slug,title,date,expiryDate,publishDate,draft,permalink,kind,section\n",
            "content/posts/plain.md,,\"Title, with comma\",2026-05-01T00:00:00Z,,,true,,,posts\n",
            "content/posts/future.md,,Future,2099-01-01T00:00:00Z,,,false,,,posts\n",
            "content/posts/bundle/index.md,,Bundle,2026-04-01T00:00:00Z,,,false,,,posts\n",
            "content/posts/nested/named.md,,Named,2026-03-01T00:00:00Z,,,false,,,posts\n",
            "content/posts/bundle/image.png,,Image,,,,false,,,posts\n",
            "content/posts/notes.txt,,Notes,,,,false,,,posts\n",
            "content/pages/page.md,,Page,,,,false,,,pages\n",
        );
        let posts = parse_posts(site.root(), csv).expect("parse Hugo CSV");
        assert_eq!(posts.len(), 4);
        assert_eq!(posts[0].title, "Title, with comma");
        assert!(posts[0].draft);
        assert!(posts.iter().any(|post| post.title == "Future"));
        assert!(
            posts
                .iter()
                .any(|post| post.path.ends_with("bundle/index.md"))
        );
        assert!(
            posts
                .iter()
                .any(|post| post.path.ends_with("nested/named.md"))
        );
        assert!(
            posts
                .iter()
                .all(|post| post.path.starts_with(site.root().join("content/posts")))
        );
        assert_eq!(
            fs::read_to_string(site.root().join("content/posts/plain.md")).unwrap(),
            TOML
        );
    }

    #[test]
    fn rejects_paths_outside_posts_and_bad_rows_or_front_matter() {
        let site = Site::new();
        site.write("content/pages/page.md", TOML);
        let csv = concat!(
            "path,title,date,draft,section\n",
            "content/pages/page.md,Page,,false,posts\n",
        );
        assert!(parse_posts(site.root(), csv).unwrap().is_empty());

        let malformed =
            "path,title,date,draft,section\ncontent/posts/missing.md,Missing,,false,posts\n";
        assert!(
            parse_posts(site.root(), malformed)
                .unwrap_err()
                .contains("missing.md")
        );

        site.write("content/posts/bad.md", "+++\ndraft = maybe\n+++\nbody\n");
        let bad_front_matter = "path,title,date,section\ncontent/posts/bad.md,Bad,,posts\n";
        assert!(
            parse_posts(site.root(), bad_front_matter)
                .unwrap_err()
                .contains("invalid TOML front matter")
        );
    }

    #[test]
    fn reports_missing_csv_columns_and_invalid_draft_values() {
        let site = Site::new();
        site.write("content/posts/one.md", TOML);
        assert!(
            parse_posts(site.root(), "path,title\none,One\n")
                .unwrap_err()
                .contains("date")
        );
        let csv = "path,title,date,draft,section\ncontent/posts/one.md,One,,maybe,posts\n";
        assert!(
            parse_posts(site.root(), csv)
                .unwrap_err()
                .contains("invalid draft value")
        );

        let malformed_row =
            "path,title,date,draft,section\ncontent/posts/one.md,One,,false,posts,extra\n";
        assert!(
            parse_posts(site.root(), malformed_row)
                .unwrap_err()
                .contains("invalid Hugo list CSV row")
        );

        let malformed_date =
            "path,title,date,draft,section\ncontent/posts/one.md,One,not-a-date,false,posts\n";
        let error = parse_posts(site.root(), malformed_date).unwrap_err();
        assert!(error.contains("invalid date"));
        assert!(error.contains("content/posts/one.md"));
    }

    #[test]
    fn falls_back_to_toml_draft_only_when_column_is_missing() {
        let site = Site::new();
        site.write("content/posts/one.md", TOML);
        let csv = "path,title,date,section\ncontent/posts/one.md,One,,posts\n";
        assert!(!parse_posts(site.root(), csv).unwrap()[0].draft);
    }

    #[test]
    fn filters_case_insensitively_and_sorts_deterministically() {
        let posts = vec![
            Post {
                path: PathBuf::from("z.md"),
                title: "Alpha".into(),
                date: "2025-01-01".into(),
                draft: true,
            },
            Post {
                path: PathBuf::from("b.md"),
                title: "ALPHA".into(),
                date: "2025-01-01".into(),
                draft: false,
            },
            Post {
                path: PathBuf::from("a.md"),
                title: "Alpha newer".into(),
                date: "2026-01-01".into(),
                draft: false,
            },
            Post {
                path: PathBuf::from("c.md"),
                title: "Alpha undated".into(),
                date: String::new(),
                draft: false,
            },
        ];
        let filtered = filtered_posts(&posts, "alpha", PostFilter::Published);
        assert_eq!(
            filtered
                .iter()
                .map(|post| post.path.as_path())
                .collect::<Vec<_>>(),
            vec![Path::new("a.md"), Path::new("b.md"), Path::new("c.md")]
        );
        assert_eq!(filtered_posts(&posts, "ALPHA", PostFilter::Drafts).len(), 1);
        assert_eq!(filtered_posts(&posts, "missing", PostFilter::All).len(), 0);
    }

    #[test]
    fn sorts_rfc3339_offsets_by_instant_and_zero_date_as_missing() {
        let posts = vec![
            Post {
                path: PathBuf::from("offset-later-path.md"),
                title: "Offset date".into(),
                date: "2024-01-01T00:30:00+01:00".into(),
                draft: false,
            },
            Post {
                path: PathBuf::from("zulu.md"),
                title: "Zulu date".into(),
                date: "2023-12-31T23:45:00Z".into(),
                draft: false,
            },
            Post {
                path: PathBuf::from("b-zero.md"),
                title: "Zero date".into(),
                date: "0001-01-01T00:00:00Z".into(),
                draft: false,
            },
            Post {
                path: PathBuf::from("a-empty.md"),
                title: "Empty date".into(),
                date: String::new(),
                draft: false,
            },
        ];
        let sorted = filtered_posts(&posts, "", PostFilter::All);
        assert_eq!(
            sorted
                .iter()
                .map(|post| post.path.as_path())
                .collect::<Vec<_>>(),
            vec![
                Path::new("zulu.md"),
                Path::new("offset-later-path.md"),
                Path::new("a-empty.md"),
                Path::new("b-zero.md"),
            ]
        );
    }

    #[test]
    fn validates_slug_character_set_and_rejects_traversal() {
        assert!(validate_slug("a-useful-post-2").is_ok());
        for slug in [
            "",
            "../post",
            "/post",
            "Upper",
            "with_space",
            "dot.post",
            "two/parts",
        ] {
            assert!(validate_slug(slug).is_err(), "accepted {slug:?}");
        }
    }
}
