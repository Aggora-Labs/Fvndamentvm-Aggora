//! Story 26.1 (D-919, D-925): no constant of a consensus directory is without a home.
//!
//! [`scan`] reads every non-test `const` and `static` (private ones included, and `hash_domain!` labels) of every source file under the
//! directories of `docs/consensus-paths.txt`. Each must have exactly one of: a register section 2 row of its name, a line of
//! `inventory.txt` (an exemption, a derived value, or a rule an existing genesis line carries), or a line of `owed_carrier.txt` (a rule
//! still owed a carrier). A literal with no name is listed as `inline:<source text>`.
//!
//! ⚠️ **What the scan cannot see:** a limit or a label written as a literal in a function (only the ones listed are held); a constant a
//! macro builds from its arguments (a `const` written inside a `macro_rules!` body is seen, under its `$` name, the expansion is not);
//! `include!` and build-script output; a rule that is an enum discriminant, a struct default or a `const fn` body; a constant of a crate
//! or a file outside the directories; `bin` and test files. Two `cfg` variants of one name in one module share one entry. It reads no
//! value, so a changed value is the register's business, not this test's.

use super::*;

const INVENTORY: &str = include_str!("inventory.txt");
const OWED: &str = include_str!("owed_carrier.txt");
const MANIFEST_CODE: &str = include_str!("../../../../base_layer/core/src/blocks/genesis_manifest.rs");

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    file: String,
    name: String,
    line: usize,
    /// The source lines of the item, line comments cut.
    def: String,
}

/// What [`scan`] finds in one file: its constants, and the modules it declares for tests only (`#[cfg(test)] mod x;`).
#[derive(Debug, Default)]
struct Scanned {
    items: Vec<Item>,
    test_modules: Vec<String>,
    /// Every function outside test code, qualified as the items are.
    functions: Vec<String>,
}

/// Identifiers (a macro's `$name` included), `::`, `->`, `=>` and single characters, each with its line. Comments and literals are gone.
fn tokens(src: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (n, line) in strip_source(src).iter().enumerate() {
        let c: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < c.len() {
            let start = i;
            if is_word(c[i]) || c[i] == '$' {
                i += 1;
                while i < c.len() && is_word(c[i]) {
                    i += 1;
                }
            } else if matches!((c[i], c.get(i + 1)), (':', Some(':')) | ('-' | '=', Some('>'))) {
                i += 2;
            } else {
                i += 1;
                if c[start].is_whitespace() {
                    continue;
                }
            }
            out.push((c[start..i].iter().collect(), n + 1));
        }
    }
    out
}

fn scan(file: &str, src: &str) -> Scanned {
    let toks = tokens(src);
    let t = |k: usize| toks.get(k).map_or("", |x| x.0.as_str());
    let lines: Vec<&str> = src.lines().collect();
    let def = |from: usize, to: usize| {
        let (a, b) = (toks[from].1, toks[to.min(toks.len() - 1)].1);
        lines[a - 1..b].iter().map(|l| l.split("//").next().unwrap_or("").trim()).collect::<Vec<_>>().join(" ")
    };
    // The index of the token that ends the item starting at `from`: its `;`, or the `}` that closes its body.
    let item_end = |from: usize, body_ends_it: bool| {
        let mut depth = 0i64;
        let mut k = from;
        while k < toks.len() {
            match t(k) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    depth -= 1;
                    if depth < 0 {
                        return k.saturating_sub(1);
                    }
                    if body_ends_it && depth == 0 && t(k) == "}" {
                        return k;
                    }
                },
                ";" if depth == 0 => return k,
                _ => {},
            }
            k += 1;
        }
        k
    };
    let close_bracket = |from: usize| {
        let mut depth = 0i64;
        let mut k = from;
        while k < toks.len() {
            if t(k) == "[" {
                depth += 1;
            } else if t(k) == "]" {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            k += 1;
        }
        k
    };

    let mut out = Scanned::default();
    let mut scopes: Vec<Option<String>> = Vec::new();
    let mut pending: Option<String> = None;
    // Open `(` and `[`: the `;` of an array type in a signature does not end the item being named.
    let mut nest = 0i64;
    let mut i = 0;
    while i < toks.len() {
        let word = t(i);
        let prev = if i == 0 { "" } else { t(i - 1) };
        if word == "#" {
            let inner = t(i + 1) == "!";
            let open = i + 1 + usize::from(inner);
            let end = close_bracket(open);
            let attr: Vec<&str> = (open + 1..end).map(t).collect();
            i = end + 1;
            if attr.starts_with(&["cfg", "(", "test", ")"]) || attr.starts_with(&["cfg", "(", "all", "(", "test"]) {
                if inner {
                    return Scanned::default();
                }
                while t(i) == "#" {
                    i = close_bracket(i + 1) + 1;
                }
                let end = item_end(i, true);
                if let Some(m) = (i..end).find(|k| t(*k) == "mod") {
                    if t(m + 2) == ";" {
                        out.test_modules.push(t(m + 1).to_string());
                    }
                }
                i = end + 1;
            }
            continue;
        }
        let starts_a_name = |s: &str| s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$');
        if matches!(word, "mod" | "fn" | "trait") && starts_a_name(t(i + 1)) {
            if word == "fn" {
                out.functions.push(scopes.iter().flatten().map(String::as_str).chain([t(i + 1)]).collect::<Vec<_>>().join("::"));
            }
            pending = Some(t(i + 1).to_string());
            i += 2;
            continue;
        }
        if word == "impl" && matches!(prev, "" | "}" | ";" | "]" | "{" | "unsafe") {
            // The implementing type: the last name outside angle brackets, after `for` if there is one.
            let (mut k, mut angle, mut name) = (i + 1, 0i64, "impl");
            while k < toks.len() && t(k) != "{" && t(k) != "where" {
                match t(k) {
                    "<" => angle += 1,
                    ">" => angle -= 1,
                    "for" if angle == 0 => name = "impl",
                    w if angle == 0 && starts_a_name(w) => name = w,
                    _ => {},
                }
                k += 1;
            }
            pending = Some(name.to_string());
            while k < toks.len() && t(k) != "{" {
                k += 1;
            }
            i = k;
            continue;
        }
        let qualified = |scopes: &[Option<String>], name: &str| {
            scopes.iter().flatten().map(String::as_str).chain([name]).collect::<Vec<_>>().join("::")
        };
        match word {
            "{" => scopes.push(pending.take()),
            "}" => {
                scopes.pop();
            },
            "(" | "[" => nest += 1,
            ")" | "]" => nest -= 1,
            ";" if nest == 0 => pending = None,
            // Not `*const T`, not a const generic, not the lifetime `'static`.
            "const" | "static" if !matches!(prev, "*" | "<" | "," | "'") => {
                let mut k = i + 1;
                while matches!(t(k), "mut" | "ref") {
                    k += 1;
                }
                let name = t(k);
                if starts_a_name(name) && !matches!(name, "fn" | "unsafe" | "extern" | "async" | "_") && matches!(t(k + 1), ":" | "=") {
                    let end = item_end(i, false);
                    // A trait's declaration with no value holds nothing.
                    if (k..end).any(|x| t(x) == "=") {
                        out.items.push(Item { file: file.to_string(), name: qualified(&scopes, name), line: toks[i].1, def: def(i, end) });
                    }
                    // Walk on into the initialiser, so a `const` inside it is seen too.
                    i = k + 1;
                    continue;
                }
            },
            "hash_domain" if t(i + 1) == "!" => {
                let end = item_end(i, false);
                out.items.push(Item { file: file.to_string(), name: t(i + 3).to_string(), line: toks[i].1, def: def(i, end) });
                i = end + 1;
                continue;
            },
            _ => {},
        }
        i += 1;
    }
    out
}

/// Every constant of the consensus directories, the files of test-only modules left out.
fn scan_tree() -> Vec<Item> {
    scan_all().0
}

/// The constants and the functions (file, qualified name) of the consensus directories.
fn scan_all() -> (Vec<Item>, BTreeSet<(String, String)>) {
    let mut functions = BTreeSet::new();
    let root = repo_root();
    let (mut items, mut skipped) = (Vec::new(), Vec::new());
    for d in path_list() {
        let mut files = Vec::new();
        rust_files(&root.join(&d), &mut files);
        for f in files {
            let rel = f.strip_prefix(&root).expect("under root").to_string_lossy().into_owned();
            let found = scan(&rel, &fs::read_to_string(&f).expect("readable"));
            items.extend(found.items);
            functions.extend(found.functions.into_iter().map(|name| (rel.clone(), name)));
            let (dir, base) = rel.rsplit_once('/').expect("a file in a folder");
            let stem = base.trim_end_matches(".rs");
            let home = if matches!(stem, "mod" | "lib") { dir.to_string() } else { format!("{dir}/{stem}") };
            skipped.extend(found.test_modules.into_iter().map(|m| format!("{home}/{m}")));
        }
    }
    items.retain(|i| !skipped.iter().any(|s| i.file == format!("{s}.rs") || i.file.starts_with(&format!("{s}/"))));
    functions.retain(|(file, _)| !skipped.iter().any(|s| *file == format!("{s}.rs") || file.starts_with(&format!("{s}/"))));
    (items, functions)
}

#[derive(Debug)]
struct Entry {
    class: String,
    file: String,
    name: String,
    link: String,
    /// The manifest line an owed entry is to be carried by; empty for the others.
    carrier: String,
    reason: String,
}

fn lines_of(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
}

/// The entries of both lists. An owed entry reads as class `consensus` with the link `owed`.
fn entries(inventory: &str, owed: &str, problems: &mut Vec<String>) -> Vec<Entry> {
    let mut out = Vec::new();
    for l in lines_of(inventory) {
        match l.split(" | ").collect::<Vec<_>>()[..] {
            [class, file, name, link, reason] => out.push(Entry {
                class: class.into(),
                file: file.into(),
                name: name.into(),
                link: link.into(),
                carrier: String::new(),
                reason: reason.into(),
            }),
            _ => problems.push(format!("inventory.txt: not five cells: {l}")),
        }
    }
    for l in lines_of(owed) {
        match l.split(" | ").collect::<Vec<_>>()[..] {
            [file, name, form, carrier, reason] => {
                // A function is carried by a known answer and a constant by a line with its value.
                let function = name.starts_with("fn:");
                let fits = match form {
                    "kat" => function && carrier.starts_with("kat."),
                    "line" => !function && !name.starts_with("inline:") && carrier.starts_with("constant."),
                    _ => false,
                };
                if !fits {
                    problems.push(format!("owed_carrier.txt: `kat` is a `fn:` name with a `kat.` line, `line` a constant with a `constant.` line: {l}"));
                }
                out.push(Entry {
                    class: "consensus".into(),
                    file: file.into(),
                    name: name.into(),
                    link: "owed".into(),
                    carrier: carrier.into(),
                    reason: reason.into(),
                });
            },
            _ => problems.push(format!("owed_carrier.txt: not five cells: file, name, form, line, reason: {l}")),
        }
    }
    out
}

/// Register section 2: name to (class, value).
fn register_rows() -> BTreeMap<String, (String, String)> {
    rows(REGISTER, "2. ").iter().map(|r| (untick(&r[0]), (untick(&r[1]), untick(&r[2])))).collect()
}

/// Constants with no home, with two, and entries that name nothing.
fn home_problems(
    items: &[Item],
    functions: &BTreeSet<(String, String)>,
    entries: &[Entry],
    rows: &BTreeMap<String, (String, String)>,
    source: &dyn Fn(&str) -> String,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut listed = BTreeSet::new();
    for e in entries {
        if !listed.insert((e.file.as_str(), e.name.as_str())) {
            problems.push(format!("`{}` of {} is listed twice", e.name, e.file));
        }
        if let Some(function) = e.name.strip_prefix("fn:") {
            if !functions.contains(&(e.file.clone(), function.to_string())) {
                problems.push(format!("`{}` is listed for {} and is not a function of it", e.name, e.file));
            }
            continue;
        }
        match e.name.strip_prefix("inline:") {
            Some(text) => {
                if !source(&e.file).lines().any(|l| !l.trim_start().starts_with("//") && l.contains(text)) {
                    problems.push(format!("{}: the listed literal `{text}` is not there", e.file));
                }
            },
            None => {
                if !items.iter().any(|i| i.file == e.file && i.name == e.name) {
                    problems.push(format!("`{}` is listed for {} and is not a constant of it", e.name, e.file));
                }
            },
        }
        if e.link == "owed" && rows.contains_key(&e.name) {
            problems.push(format!("`{}` is owed a carrier and has a register row: remove the owed entry", e.name));
        }
    }
    // A row is the home of one constant of its name, the one that no list names.
    let mut by_row: BTreeMap<&str, &str> = BTreeMap::new();
    for i in items {
        if listed.contains(&(i.file.as_str(), i.name.as_str())) {
            continue;
        }
        if !rows.contains_key(&i.name) {
            problems.push(format!(
                "{}:{}: `{}` has no register row, no line of inventory.txt and no line of owed_carrier.txt",
                i.file, i.line, i.name
            ));
        } else if let Some(other) = by_row.insert(&i.name, &i.file) {
            problems.push(format!("`{}` is in {other} and in {}: one register row holds one of them", i.name, i.file));
        }
    }
    problems
}

/// The right-hand side of a definition, without spaces or digit separators.
fn value_of(def: &str) -> String {
    let rhs = def.split_once('=').map_or("", |x| x.1);
    squash(rhs.trim().trim_end_matches(';'))
}

/// A definition without its spacing and digit separators.
fn squash(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && *c != '_').collect()
}

/// D-925: an entry has one of the register's classes and a one-sentence reason, and its link holds what its class claims.
fn entry_problems(
    items: &[Item],
    entries: &[Entry],
    rows: &BTreeMap<String, (String, String)>,
    source: &dyn Fn(&str) -> String,
    manifests: &[(Network, Inputs)],
) -> Vec<String> {
    let mut problems = Vec::new();
    let item = |file: &str, name: &str| items.iter().find(|i| i.file == file && i.name == name);
    let in_manifests = |line: &str| manifests.iter().all(|(_, m)| m.get(line).is_some());
    for e in entries {
        let who = format!("`{}` of {}", e.name, e.file);
        if !CLASSES.contains(&e.class.as_str()) {
            problems.push(format!("{who}: `{}` is not one of the classes {CLASSES:?}", e.class));
        }
        if !e.reason.ends_with('.') || e.reason.contains(". ") || e.reason.len() < 20 {
            problems.push(format!("{who}: the reason must be one sentence"));
        }
        if let Some(row) = e.link.strip_prefix("row:").filter(|l| !l.contains(' ')) {
            if rows.get(row).is_none_or(|r| r.0 != e.class) {
                problems.push(format!("{who}: no register row `{row}` of class `{}`", e.class));
            }
            continue;
        }
        match e.class.as_str() {
            "consensus" if e.link == "owed" => {},
            // A line of `rule_inputs`, which the file's own `genesis_values` fills.
            "consensus" if e.link.starts_with("value:") => {
                let line = e.link.trim_start_matches("value:");
                if !in_manifests(line) {
                    problems.push(format!("{who}: a genesis manifest has no line `{line}`"));
                }
            },
            // Story 26.9: a known-answer line that calls the function.
            "consensus" if e.link.starts_with("kat:") => {
                let line = e.link.trim_start_matches("kat:");
                if !e.name.starts_with("fn:") || !line.starts_with("kat.") || !in_manifests(line) {
                    problems.push(format!("{who}: a `kat:` link is a function with a manifest line `kat.<name>`, not `{line}`"));
                }
            },
            "consensus" => match e.link.strip_prefix("line:") {
                Some(link) => {
                    let (line, word) = link.split_once('@').unwrap_or((link, ""));
                    if !in_manifests(line) {
                        problems.push(format!("{who}: a genesis manifest has no line `{line}`"));
                    }
                    if word.is_empty() || !has_word(MANIFEST_CODE, word) {
                        problems.push(format!("{who}: genesis_manifest.rs does not use `{word}`"));
                    }
                },
                None => problems.push(format!("{who}: a rule is carried by a line or a row, or belongs in owed_carrier.txt")),
            },
            "derived" => {
                let Some((from, proof)) = e.link.split_once(' ') else {
                    problems.push(format!("{who}: a derived link is `<source> <proof>`"));
                    continue;
                };
                let Some(me) = item(&e.file, &e.name) else {
                    // A literal with no name: only the text proof applies to it.
                    if !proof.strip_prefix("text:").is_some_and(|needle| source(&e.file).contains(needle)) {
                        problems.push(format!("{who}: proof `{proof}` does not hold"));
                    }
                    continue;
                };
                let (kind, name) = from.split_once(':').unwrap_or((from, ""));
                // The source is a rule with a home: a register row, a manifest line, or a constant listed or rowed as consensus.
                let has_home = match kind {
                    "row" => rows.contains_key(name),
                    "line" => in_manifests(name),
                    "item" => {
                        rows.get(name).is_some_and(|r| r.0 == "consensus" || r.0 == "circuit") ||
                            entries.iter().any(|x| x.name == name && matches!(x.class.as_str(), "consensus" | "circuit"))
                    },
                    _ => false,
                };
                if !has_home {
                    problems.push(format!("{who}: its source `{from}` is no rule with a home"));
                }
                let holds = if let Some(needle) = proof.strip_prefix("text:") {
                    source(&e.file).contains(needle)
                } else if let Some((file, needle)) = proof.strip_prefix("textin:").and_then(|p| p.split_once('#')) {
                    source(file).contains(needle)
                } else if let Some((file, other)) = proof.strip_prefix("equals-item:").and_then(|p| p.split_once('#')) {
                    item(file, other).is_some_and(|o| value_of(&o.def) == value_of(&me.def))
                } else if proof == "equals" {
                    rows.get(name).is_some_and(|r| r.1.replace('_', "") == value_of(&me.def))
                } else if let Some(definition) = proof.strip_prefix("is:") {
                    // The whole definition: `X / 2` or `X - 1000` still names `X`, and is another rule.
                    value_of(&me.def) == squash(definition)
                } else {
                    false
                };
                if !holds {
                    problems.push(format!("{who}: proof `{proof}` of `{from}` does not hold"));
                }
            },
            _ => {
                if e.link != "-" {
                    problems.push(format!("{who}: an exemption of class `{}` has the link `-`", e.class));
                }
            },
        }
    }
    problems
}

fn read(file: &str) -> String {
    fs::read_to_string(repo_root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

#[test]
fn story_1_27_every_pub_const_under_the_consensus_directories_has_a_register_row_or_a_reasoned_exemption() {
    let (items, functions) = scan_all();
    assert!(items.len() > 400, "the scan read the sources: {} constants", items.len());
    let mut problems = Vec::new();
    let entries = entries(INVENTORY, OWED, &mut problems);
    problems.extend(home_problems(&items, &functions, &entries, &register_rows(), &read));
    assert!(problems.is_empty(), "the inventory and the code part:\n  {}", problems.join("\n  "));
}

#[test]
fn story_1_27_every_exemption_names_a_reason_and_a_class() {
    let items = scan_tree();
    let manifests: Vec<(Network, Inputs)> = NETS.iter().map(|(_, n)| (*n, Inputs::for_network(*n))).collect();
    let rows = register_rows();
    let mut problems = Vec::new();
    let listed = entries(INVENTORY, OWED, &mut problems);
    problems.extend(entry_problems(&items, &listed, &rows, &read, &manifests));
    assert!(problems.is_empty(), "an entry does not hold:\n  {}", problems.join("\n  "));

    // Each way an entry can be hollow is seen to fail.
    let bad = "trusted | a.rs | A | - | A reason long enough to be read.\n\
               inert | a.rs | B | - | \n\
               local-policy | a.rs | C | owed | A reason long enough to be read.\n\
               consensus | a.rs | D | - | A reason long enough to be read.\n\
               consensus | a.rs | E | line:no.such.line@x | A reason long enough to be read.\n\
               derived | a.rs | F | item:NOTHING names | A reason long enough to be read.\n";
    let mut problems = Vec::new();
    let listed = entries(bad, "", &mut problems);
    let fixture = scan("a.rs", "const F: u8 = 1;\n").items;
    problems.extend(entry_problems(&fixture, &listed, &rows, &|_| String::new(), &manifests));
    for name in ["A", "B", "C", "D", "E", "F"] {
        assert!(problems.iter().any(|p| p.starts_with(&format!("`{name}` of a.rs"))), "{name}: {problems:?}");
    }
    // The form of an owed entry, its name and its line go together.
    for bad in [
        "a.rs | A | digest | constant.A | A reason long enough to be read.",
        "a.rs | inline:x | line | constant.x | A reason long enough to be read.",
        "a.rs | A | kat | kat.a | A reason long enough to be read.",
        "a.rs | fn:a | line | constant.a | A reason long enough to be read.",
        "a.rs | fn:a | kat | constant.a | A reason long enough to be read.",
        "a.rs | fn:a | kat | A reason long enough to be read.",
    ] {
        let mut problems = Vec::new();
        entries("", bad, &mut problems);
        assert_eq!(problems.len(), 1, "{bad}: {problems:?}");
    }
}

#[test]
fn story_1_27_a_derived_constant_whose_definition_changes_fails_the_inventory() {
    let items = scan_tree();
    let manifests: Vec<(Network, Inputs)> = NETS.iter().map(|(_, n)| (*n, Inputs::for_network(*n))).collect();
    let rows = register_rows();
    let listed = entries(INVENTORY, OWED, &mut Vec::new());
    let exact: Vec<&Entry> = listed.iter().filter(|e| e.link.contains(" is:")).collect();
    assert!(exact.len() >= 14, "the exact definitions were read: {}", exact.len());
    let refused = |e: &Entry, change: &dyn Fn(&str) -> String| {
        let mut changed = items.clone();
        for i in changed.iter_mut().filter(|i| i.file == e.file && i.name == e.name) {
            i.def = format!("{};", change(i.def.trim_end_matches(';')));
        }
        let found = entry_problems(&changed, std::slice::from_ref(e), &rows, &read, &manifests);
        let proof = format!("`{}` of {}: proof `is:", e.name, e.file);
        // The source may be a constant of another entry, so only this proof's verdict is read.
        found.iter().any(|p| p.starts_with(&proof))
    };
    for e in &exact {
        assert!(!refused(e, &|def| def.to_string()), "`{}` holds as written", e.name);
        assert!(refused(e, &|def| format!("{def} / 2")), "`{}` halved is not seen", e.name);
    }
    for (name, tail) in [("MAX_BLOCK_BYTES", " / 2"), ("ROOT_RETENTION", " - 1000")] {
        let e = exact.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("{name} has no exact definition"));
        assert!(refused(e, &|def| format!("{def}{tail}")), "`{name}{tail}` is not seen");
    }
}

#[test]
fn story_1_27_a_new_consensus_constant_with_no_row_fails_the_inventory() {
    let source = r##"
        // pub const IN_A_COMMENT: u8 = 1;
        /* const IN_A_BLOCK_COMMENT: u8 = 1; */
        const TEXT: &str = "pub const IN_A_STRING: u8 = 1; {";
        const RAW: &str = r#"const IN_A_RAW_STRING: u8 = 1; "}"#;
        #[cfg(test)]
        mod tests {
            const IN_A_TEST_MODULE: [u8; 2] = [1, 2];
        }
        #[cfg(test)]
        const TEST_ONLY: [u8; 2] = [1, 2];
        #[cfg(test)]
        mod story;
        pub const NEW_RULE: u64 = 7;
        pub(crate) static NEW_STATIC: [u8; 2] = [b'{', b'}'];
        const fn not_an_item<const N: usize>(p: *const u8, s: &'static str, a: [u8; 2]) -> usize {
            static CACHE: OnceLock<Result<u8, u8>> = OnceLock::new();
            const IN_A_FUNCTION: usize = 1;
            N
        }
        impl<T: Into<u8>> Wire for Item<T> {
            const IN_AN_IMPL: Option<(u8, u8)> = None;
        }
        trait Wire {
            const DECLARED_ONLY: usize;
        }
        macro_rules! tag {
            ($name:ident) => {
                const $name: u8 = 1;
            };
        }
        hash_domain!(NewDomain, "a.label", 1);
    "##;
    let found = scan("x.rs", source);
    let names: Vec<&str> = found.items.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, [
        "TEXT",
        "RAW",
        "NEW_RULE",
        "NEW_STATIC",
        "not_an_item::CACHE",
        "not_an_item::IN_A_FUNCTION",
        "Item::IN_AN_IMPL",
        "$name",
        "NewDomain",
    ]);
    assert_eq!(found.test_modules, ["story"]);

    let problems = home_problems(&found.items, &BTreeSet::new(), &[], &register_rows(), &|_| String::new());
    assert_eq!(problems.len(), names.len(), "{problems:?}");
    assert!(problems.iter().any(|p| p.starts_with("x.rs:14: `NEW_RULE` has no register row")), "{problems:?}");

    // A second constant of a row's name is not covered by the row.
    let twice = [scan("a.rs", "const ROOT_WINDOW_LEN: u64 = 200;").items, scan("b.rs", "const ROOT_WINDOW_LEN: u64 = 1;").items].concat();
    let problems = home_problems(&twice, &BTreeSet::new(), &[], &register_rows(), &|_| String::new());
    assert!(problems.len() == 1 && problems[0].contains("one register row holds one of them"), "{problems:?}");
}

#[test]
fn story_1_27_a_kat_entry_whose_function_is_gone_fails_the_inventory() {
    let source = "
        fn kept() {}
        impl Wire for Item { fn write_wire(&self) {} }
        #[cfg(test)]
        mod tests { fn tested() {} }
    ";
    let functions: BTreeSet<(String, String)> = scan("x.rs", source).functions.into_iter().map(|f| ("x.rs".to_string(), f)).collect();
    let owed: String = ["kept", "Item::write_wire", "write_wire", "gone", "tests::tested"]
        .iter()
        .map(|f| format!("x.rs | fn:{f} | kat | kat.x | A reason long enough to be read.\n"))
        .collect();
    let mut problems = Vec::new();
    let listed = entries("", &owed, &mut problems);
    problems.extend(home_problems(&[], &functions, &listed, &register_rows(), &|_| String::new()));
    let refused: Vec<&str> = problems.iter().filter_map(|p| p.split('`').nth(1)).collect();
    assert_eq!(refused, ["fn:write_wire", "fn:gone", "fn:tests::tested"], "{problems:?}");

    // Every listed function of the tree is one the scan finds, and each is seen to be missed.
    let (_, functions) = scan_all();
    let listed = entries(INVENTORY, OWED, &mut Vec::new());
    let kats: Vec<&Entry> = listed.iter().filter(|e| e.name.starts_with("fn:")).collect();
    assert!(kats.len() >= 100, "the behaviour entries were read: {}", kats.len());
    for e in kats {
        let mut without = functions.clone();
        assert!(without.remove(&(e.file.clone(), e.name[3..].to_string())), "{} of {}", e.name, e.file);
        let found = home_problems(&[], &without, std::slice::from_ref(e), &register_rows(), &read);
        assert!(found.iter().any(|p| p.starts_with(&format!("`{}` is listed for", e.name))), "{}: {found:?}", e.name);
    }
}

// Story 26.2: the value lines.

/// The integer a definition's right-hand side gives: literals, `+ - * / <<`, parentheses, `as <type>`, `u16::MAX` and the names of other
/// scanned constants (`named` resolves one). `None` for anything else.
fn integer(expr: &str, named: &dyn Fn(&str) -> Option<u128>) -> Option<u128> {
    fn level(t: &[String], i: &mut usize, min: u8, named: &dyn Fn(&str) -> Option<u128>) -> Option<u128> {
        let word = t.get(*i)?.clone();
        *i += 1;
        let mut left = if word == "(" {
            let inner = level(t, i, 0, named)?;
            *i += 1;
            inner
        } else if word.starts_with(|c: char| c.is_ascii_digit()) {
            let n = word.replace('_', "");
            match n.get(..2) {
                Some("0x") => u128::from_str_radix(&n[2..], 16).ok()?,
                Some("0b") => u128::from_str_radix(&n[2..], 2).ok()?,
                _ => n.parse().ok()?,
            }
        } else if word == "u16::MAX" {
            u128::from(u16::MAX)
        } else {
            named(&word)?
        };
        while let Some(op) = t.get(*i).map(String::as_str) {
            let strength = match op {
                "as" => {
                    *i += 2;
                    continue;
                },
                "*" | "/" => 3,
                "+" | "-" => 2,
                "<<" => 1,
                _ => break,
            };
            if strength <= min {
                break;
            }
            *i += 1;
            let right = level(t, i, strength, named)?;
            left = match op {
                "*" => left.checked_mul(right)?,
                "/" => left.checked_div(right)?,
                "+" => left.checked_add(right)?,
                "-" => left.checked_sub(right)?,
                _ => left.checked_shl(u32::try_from(right).ok()?)?,
            };
        }
        Some(left)
    }
    let mut tokens: Vec<String> = Vec::new();
    let chars: Vec<char> = expr.chars().collect();
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == ':';
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let mut end = at + 1;
        if part(c) {
            while end < chars.len() && part(chars[end]) {
                end += 1;
            }
        } else if c == '<' && chars.get(end) == Some(&'<') {
            end += 1;
        }
        if !c.is_whitespace() {
            tokens.push(chars[at..end].iter().collect());
        }
        at = end;
    }
    let mut i = 0;
    let value = level(&tokens, &mut i, 0, named)?;
    (i == tokens.len()).then_some(value)
}

/// The right-hand side of a `const`, as written.
fn written(def: &str) -> &str {
    def.split_once('=').map_or("", |x| x.1).trim().trim_end_matches(';').trim()
}

/// The variants of `ListId`, in declaration order: the number each list is rendered as.
fn list_numbers(source: &dyn Fn(&str) -> String, file: &str) -> Vec<String> {
    let text = source(file);
    let body = text.split_once("pub enum ListId {").map_or("", |x| x.1).split_once('}').map_or("", |x| x.0);
    body.lines().map(str::trim).filter(|l| !l.starts_with(['/', '#']) && !l.is_empty()).map(|l| l.trim_end_matches(',').to_string()).collect()
}

/// What the genesis line of the scanned constant `item` must say, read from its definition. `None` when the definition cannot be read.
fn defined_value(items: &[Item], item: &Item, source: &dyn Fn(&str) -> String, depth: u8) -> Option<String> {
    let rhs = written(&item.def);
    let of = |name: &str| items.iter().find(|i| i.file == item.file && i.name == name);
    let lists = |def: &str, numbers: &[String]| -> Vec<String> {
        def.split("ListId::")
            .skip(1)
            .filter_map(|rest| {
                let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                numbers.iter().position(|n| *n == name && name != "TestSeventh").map(|p| p.to_string())
            })
            .collect()
    };
    let slots = |def: &str| lists(def, &list_numbers(source, &item.file)).iter().map(|n| format!("{n}/0")).collect::<Vec<_>>().join(",");
    match item.name.as_str() {
        "VERSION_0" => return Some(slots(rhs)),
        "LIST_SETS" => {
            // The judging order, then the set `LIST_SETS` names for the genesis version.
            let order = lists(&of("ALL_LISTS")?.def, &list_numbers(source, &item.file)).join(",");
            let set = squash_keeping_names(rhs).split_once("(GENESIS_VERSION,&")?.1.split_once(')')?.0.to_string();
            return Some(format!("{order};{}", slots(written(&of(&set)?.def))));
        },
        _ => {},
    }
    let hex_of = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if let Some(text) = rhs.strip_prefix("b\"").or_else(|| rhs.strip_prefix('"')) {
        return Some(hex_of(text.strip_suffix('"')?.as_bytes()));
    }
    // A `&str` that names another constant's string.
    let named = |name: &str| -> Option<u128> {
        let last = name.rsplit("::").next()?;
        // A constant that renames another one (`const CT_LEN: usize = agc_poseidon2::CT_LEN;`) does not name itself.
        let mut found = items.iter().filter(|i| (i.name == last || i.name == name) && *i != item).collect::<Vec<_>>();
        found.sort_by_key(|i| i.file != item.file);
        let next = *found.first()?;
        (depth < 8).then(|| defined_value(items, next, source, depth + 1)?.parse().ok()).flatten()
    };
    if let Some(list) = rhs.strip_prefix('[') {
        let list = list.strip_suffix(']')?;
        if list.trim_start().starts_with('[') {
            let rows = list.split(']').filter_map(|r| r.split_once('[').map(|x| x.1));
            let row = |r: &str| Some(r.split(',').map(|n| integer(n, &named).map(|v| v.to_string())).collect::<Option<Vec<_>>>()?.join(","));
            return Some(rows.map(row).collect::<Option<Vec<_>>>()?.join(";"));
        }
        let numbers: Vec<u128> = list.split(',').filter(|n| !n.trim().is_empty()).map(|n| integer(n, &named)).collect::<Option<_>>()?;
        if item.def.contains(": Field") {
            return Some(hex_of(&numbers.iter().map(|n| u8::try_from(*n)).collect::<Result<Vec<_>, _>>().ok()?));
        }
        return Some(numbers.iter().map(ToString::to_string).collect::<Vec<_>>().join(","));
    }
    integer(rhs, &named).map(|v| v.to_string())
}

/// Spacing and newlines out, names (underscores included) kept.
fn squash_keeping_names(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The `value:` entries whose manifest line, on some network, does not say what their scanned definition says.
fn value_problems(items: &[Item], entries: &[Entry], source: &dyn Fn(&str) -> String, manifests: &[(Network, Inputs)]) -> Vec<String> {
    let mut problems = Vec::new();
    for e in entries {
        // `ALL_LISTS` shares the line of `LIST_SETS`, which reads it.
        let Some(line) = e.link.strip_prefix("value:").filter(|_| e.name != "ALL_LISTS") else { continue };
        let Some(item) = items.iter().find(|i| i.file == e.file && i.name == e.name) else {
            problems.push(format!("`{}` of {} is gone", e.name, e.file));
            continue;
        };
        let want = defined_value(items, item, source, 0);
        for (network, inputs) in manifests {
            if want.is_none() || inputs.get(line) != want.as_deref() {
                problems.push(format!("`{}`: the {network} manifest's `{line}` is {:?}, its definition gives {want:?}", e.name, inputs.get(line)));
            }
        }
    }
    problems
}

/// Lines of `rule_inputs` with no entry, and `value:` entries with no line of their own.
fn map_problems(lines: &[String], entries: &[Entry]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut used = BTreeSet::new();
    for e in entries {
        let Some(line) = e.link.strip_prefix("value:constant.") else { continue };
        let shared = e.name == "ALL_LISTS" && line == "LIST_SETS";
        if line != e.name && !shared {
            problems.push(format!("`{}` points at another constant's line `constant.{line}`", e.name));
        }
        if !shared && !used.insert(line.to_string()) {
            problems.push(format!("two entries claim the line `constant.{line}`"));
        }
    }
    let mut left: BTreeSet<&String> = lines.iter().collect();
    if left.len() != lines.len() {
        problems.push("`rule_inputs` gives one name twice".to_string());
    }
    for name in &used {
        if !left.remove(name) {
            problems.push(format!("the entry `{name}` has no line in `rule_inputs`"));
        }
    }
    problems.extend(left.iter().map(|name| format!("the line `constant.{name}` of `rule_inputs` has no entry")));
    problems
}

fn value_entries() -> Vec<Entry> {
    let mut problems = Vec::new();
    let entries = entries(INVENTORY, OWED, &mut problems);
    assert!(problems.is_empty(), "{problems:?}");
    entries.into_iter().filter(|e| e.link.starts_with("value:")).collect()
}

#[test]
fn story_26_2_every_value_entry_has_its_line_and_every_rule_line_its_entry() {
    let entries = value_entries();
    let lines: Vec<String> = rule_inputs().iter().map(|(name, _)| (*name).to_string()).collect();
    assert!(lines.len() > 100, "the files handed over their values: {}", lines.len());
    assert!(map_problems(&lines, &entries).is_empty(), "{:?}", map_problems(&lines, &entries));
    assert!(!map_problems(&lines[1..], &entries).is_empty(), "a missing line is seen");
    let mut more = lines.clone();
    more.push("A_LINE_NOBODY_LISTS".to_string());
    assert!(!map_problems(&more, &entries).is_empty(), "a line with no entry is seen");
}

/// Each line says what the scanned definition says; then each definition is changed on its own, and its line no longer agrees.
#[test]
fn story_26_2_each_value_line_follows_its_definition() {
    let items = scan_tree();
    let entries = value_entries();
    let manifests: Vec<(Network, Inputs)> = NETS.iter().map(|(_, n)| (*n, Inputs::for_network(*n))).collect();
    let problems = value_problems(&items, &entries, &read, &manifests);
    assert!(problems.is_empty(), "the lines and the definitions part:\n  {}", problems.join("\n  "));
    for e in &entries {
        let mut changed = items.clone();
        let item = changed.iter_mut().find(|i| i.file == e.file && i.name == e.name).expect("listed and scanned");
        let at = item.def.find('=').expect("a definition") + 1;
        let rhs = written(&item.def).to_string();
        let new = if e.name == "LIST_SETS" {
            rhs.replacen("&VERSION_0", "&NONE", 1)
        } else if rhs.contains("ListId::") {
            rhs.replacen("ListId::Awards", "ListId::Term", 1)
        } else if rhs.starts_with("b\"") || rhs.starts_with('"') {
            rhs.replacen('"', "\"x", 1)
        } else if rhs.starts_with('[') {
            // The first element alone.
            rhs.replacen(',', " + 1,", 1)
        } else {
            format!("({rhs}) + 1")
        };
        assert_ne!(new, rhs, "`{}`: the change took", e.name);
        item.def.truncate(at);
        item.def.push(' ');
        item.def.push_str(&new);
        item.def.push(';');
        let seen = value_problems(&changed, &entries, &read, &manifests);
        let line_of = if e.name == "ALL_LISTS" { "`LIST_SETS`".to_string() } else { format!("`{}`", e.name) };
        assert!(seen.iter().any(|p| p.starts_with(&line_of)), "`{}` changed and nothing saw it: {seen:?}", e.name);
    }
}

#[test]
fn story_26_2_the_aux_chain_line_is_each_networks_id() {
    let derived = read("genesis/MANIFEST.derived");
    for (name, network) in NETS {
        let id = derived.lines().find_map(|l| l.strip_prefix(&format!("{name}net.aux_chain_id = "))).expect("a derived id");
        assert_eq!(Inputs::for_network(network).get("merge_mining.aux_chain_id"), Some(id), "{name}");
    }
}

/// An activation is not in `G`: the manifest reads the entry at height 0. That holds only while a later entry differs from it in
/// nothing the chain reads. The coinbase maturity of the entry is the legacy Tari outputs'; AGC's is `agc_coinbase_maturity`.
#[test]
fn story_26_2_later_constants_entries_differ_only_in_fields_no_agc_rule_reads() {
    let shown = |c: &ConsensusConstants| {
        format!("{c:#?}")
            .lines()
            .filter(|l| !["effective_from_height:", "coinbase_min_maturity:"].iter().any(|f| l.trim_start().starts_with(f)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    for (name, network) in NETS {
        let entries = ConsensusConstants::for_network(network);
        for later in &entries[1..] {
            assert_eq!(shown(&entries[0]), shown(later), "{name}: a later entry changes a field G does not cover");
        }
    }
}

/// `kat.` lines of the manifest with no entry, and `kat:` entries with no line.
fn kat_problems(lines: &[String], entries: &[Entry]) -> Vec<String> {
    let listed: BTreeSet<&str> = entries.iter().filter_map(|e| e.link.strip_prefix("kat:")).collect();
    let there: BTreeSet<&str> = lines.iter().map(String::as_str).collect();
    let mut problems: Vec<String> = listed.difference(&there).map(|l| format!("the manifest has no line `{l}`")).collect();
    problems.extend(there.difference(&listed).map(|l| format!("the line `{l}` has no entry")));
    problems
}

#[test]
fn story_26_9_every_kat_entry_has_its_line_and_every_kat_line_its_entry() {
    let mut problems = Vec::new();
    let entries = entries(INVENTORY, OWED, &mut problems);
    assert!(problems.is_empty(), "{problems:?}");
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        let lines: Vec<String> =
            tari_core::blocks::genesis_kats::kats(network).iter().map(|(name, _)| format!("kat.{name}")).collect();
        assert!(kat_problems(&lines, &entries).is_empty(), "{network}: {:?}", kat_problems(&lines, &entries));
        assert!(!kat_problems(&lines[1..], &entries).is_empty(), "a missing line is seen");
        let mut more = lines.clone();
        more.push("kat.nobody".to_string());
        assert!(!kat_problems(&more, &entries).is_empty(), "a line with no entry is seen");
        let inputs = Inputs::for_network(network);
        for (name, value) in tari_core::blocks::genesis_kats::kats(network) {
            assert_eq!(inputs.get(&format!("kat.{name}")), Some(value.as_str()), "{network}: kat.{name}");
        }
    }
}
