use std::{ffi::OsString, io, path::PathBuf};

const DEFAULT_DEPTH: usize = 5;

pub const HELP: &str = "Usage: nibmd [FILE | DIRECTORY]
       nibmd [--list] [--depth LEVELS] [--search QUERY] [--include-hidden] [DIRECTORY]

With no path, browse Markdown files in the current directory.
Directories are searched up to 5 levels deep by default. Depth 0 searches
only the starting directory. Search matches relative paths (case-insensitive).
Hidden subdirectories are skipped by default.

  -l, --list            Browse Markdown files
  -d, --depth LEVELS    Set the maximum subdirectory depth
  -s, --search QUERY    Start with a path filter
      --include-hidden  Include hidden subdirectories
  -h, --help            Show this help

Set include_hidden = true in config.toml in your nibmd config directory
to include hidden subdirectories by default.

Use -- before a path that starts with a dash.
";

#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    Help,
    File(PathBuf),
    Browse {
        root: PathBuf,
        depth: usize,
        query: String,
        include_hidden: bool,
    },
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> io::Result<Launch> {
    let mut args = args.into_iter();
    let mut path = None;
    let mut browse = false;
    let mut depth = DEFAULT_DEPTH;
    let mut query = String::new();
    let mut include_hidden = false;
    let mut options = true;
    let invalid = |message: &str| io::Error::new(io::ErrorKind::InvalidInput, message.to_owned());
    while let Some(arg) = args.next() {
        match (options, arg.to_str()) {
            (true, Some("--")) => options = false,
            (true, Some("-h" | "--help")) => return Ok(Launch::Help),
            (true, Some("-l" | "--list")) => browse = true,
            (true, Some("--include-hidden")) => include_hidden = true,
            (true, Some("-d" | "--depth")) => {
                depth = args
                    .next()
                    .and_then(|value| value.to_str()?.parse().ok())
                    .ok_or_else(|| invalid("--depth requires a nonnegative integer"))?;
                browse = true;
            }
            (true, Some("-s" | "--search")) => {
                query = args
                    .next()
                    .and_then(|value| value.into_string().ok())
                    .ok_or_else(|| invalid("--search requires a text query"))?;
                browse = true;
            }
            (true, _) if arg.as_encoded_bytes().starts_with(b"-") => {
                return Err(invalid(&format!(
                    "Unknown option {}",
                    arg.to_string_lossy()
                )));
            }
            _ if path.is_some() => return Err(invalid("Expected a single file or directory")),
            _ => path = Some(PathBuf::from(arg)),
        }
    }
    Ok(match path {
        Some(path) if !browse && !path.is_dir() => Launch::File(path),
        path => Launch::Browse {
            root: path.unwrap_or_else(|| PathBuf::from(".")),
            depth,
            query,
            include_hidden,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_browse_and_direct_open() {
        assert_eq!(
            parse([]).unwrap(),
            Launch::Browse {
                root: ".".into(),
                depth: 5,
                query: String::new(),
                include_hidden: false,
            }
        );
        assert_eq!(
            parse(
                [
                    "--search",
                    "meeting notes",
                    "--depth",
                    "0",
                    "--include-hidden",
                    "docs"
                ]
                .map(Into::into)
            )
            .unwrap(),
            Launch::Browse {
                root: "docs".into(),
                depth: 0,
                query: "meeting notes".into(),
                include_hidden: true,
            }
        );
        assert_eq!(
            parse(["--", "-draft.md"].map(Into::into)).unwrap(),
            Launch::File("-draft.md".into())
        );
        assert!(parse(["--depth", "-1"].map(Into::into)).is_err());
        assert!(parse(["--search"].map(Into::into)).is_err());
    }
}
