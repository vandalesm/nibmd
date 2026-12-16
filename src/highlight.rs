use std::{ops::Range, sync::LazyLock};
use syntect::{
    easy::ScopeRangeIterator,
    parsing::{ParseState, Scope, ScopeStack, SyntaxSet},
};

pub const COLORS: [(&str, &str, &str, &str); 6] = [
    // GTK tag, Omarchy terminal color, dark fallback, light fallback.
    ("code-comment", "light_foreground", "#a1a1aa", "#52525b"),
    ("code-string", "green", "#a3d89b", "#166534"),
    ("code-keyword", "magenta", "#d8b4fe", "#6b21a8"),
    ("code-number", "yellow", "#f9cc85", "#854d0e"),
    ("code-type", "cyan", "#90d9e8", "#155e75"),
    ("code-function", "blue", "#a5c7ff", "#1e40af"),
];

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
static SCOPES: LazyLock<[(Scope, &'static str); 11]> = LazyLock::new(|| {
    [
        ("comment", "code-comment"),
        ("string", "code-string"),
        ("keyword", "code-keyword"),
        ("storage", "code-keyword"),
        ("constant", "code-number"),
        ("entity.name.type", "code-type"),
        ("support.type", "code-type"),
        ("entity.name.function", "code-function"),
        ("support.function", "code-function"),
        ("entity.name.tag", "code-keyword"),
        ("entity.other.attribute-name", "code-type"),
    ]
    .map(|(scope, tag)| (Scope::new(scope).unwrap(), tag))
});

pub fn spans(
    info: &str,
    code: &str,
    mut start: usize,
    result: &mut Vec<(&'static str, Range<usize>)>,
) {
    let Some(language) = info.split_whitespace().next() else {
        return;
    };
    let language = if language.eq_ignore_ascii_case("shell") {
        "sh"
    } else {
        language
    };
    let Some(syntax) = SYNTAXES.find_syntax_by_token(language) else {
        return;
    };

    let mut parser = ParseState::new(syntax);
    let mut scopes = ScopeStack::new();
    for line in code.split_inclusive('\n') {
        let Ok(ops) = parser.parse_line(line, &SYNTAXES) else {
            break;
        };
        for (range, op) in ScopeRangeIterator::new(&ops, line) {
            if scopes.apply(op).is_err() {
                return;
            }
            if !range.is_empty()
                && let Some(tag) = scopes.as_slice().iter().rev().find_map(|scope| {
                    SCOPES
                        .iter()
                        .find_map(|(prefix, tag)| prefix.is_prefix_of(*scope).then_some(*tag))
                })
            {
                result.push((tag, start + range.start..start + range.end));
            }
        }
        start += line.len();
    }
}
