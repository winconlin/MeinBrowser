use super::*;
pub(super) struct Annotations<'s> {
    pub globals: BTreeMap<Key, Entry<'s>>,
    pub legacy: BTreeSet<Key>,
}
pub(super) fn collect<'s>(
    index: &Index<'s>,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<Annotations<'s>, Error> {
    let mut result = Annotations {
        globals: BTreeMap::new(),
        legacy: BTreeSet::new(),
    };
    for &(source, root) in lists {
        let document = index.document(source).expect("Quelle");
        let mut list = root;
        while let Some(attribute) = child(document, list, "ExtendedAttribute") {
            let at = location(document, source, attribute);
            work.spend(1, Some(&at))?;
            let mut pending = vec![attribute];
            let mut tokens = Vec::new();
            while let Some(id) = pending.pop() {
                work.spend(1, Some(&at))?;
                if let NodeKind::Token(kind) = document.node(id).expect("Attribut").kind {
                    let text = document.text(id).expect("Token");
                    if tokens.is_empty() && text != "Global" {
                        if text == "LegacyOverrideBuiltIns" {
                            result.legacy.insert((source, root));
                        }
                        break;
                    }
                    tokens.push((kind, text));
                } else {
                    pending.extend(document.children(id).rev());
                }
            }
            if !tokens.is_empty() {
                let names = names(&tokens, &at, work)?;
                let entry = result
                    .globals
                    .entry((source, root))
                    .or_insert_with(|| Entry {
                        names: BTreeSet::new(),
                        location: at,
                    });
                entry.names.extend(names);
            }
            list = child(document, list, "ExtendedAttributes").expect("Attributrest");
        }
    }
    Ok(result)
}
fn names<'s>(
    tokens: &[(lexer::Kind, &'s str)],
    at: &Location,
    work: &Work<'_>,
) -> Result<BTreeSet<&'s str>, Error> {
    let invalid = || error(ErrorKind::GlobalForm, Some(at));
    if tokens.get(1).map(|t| t.1) != Some("=") {
        return Err(invalid());
    }
    let values = if tokens.len() == 3 {
        &tokens[2..3]
    } else if tokens.len() >= 5 && tokens[2].1 == "(" && tokens.last().expect("Token").1 == ")" {
        &tokens[3..tokens.len() - 1]
    } else {
        return Err(invalid());
    };
    if values.len() % 2 != 1 {
        return Err(invalid());
    }
    let mut result = BTreeSet::new();
    for (n, &(kind, text)) in values.iter().enumerate() {
        work.spend(1 + text.len() as u64, Some(at))?;
        if n % 2 == 0 {
            if kind != lexer::Kind::Identifier {
                return Err(invalid());
            }
            result.insert(text);
        } else if text != "," {
            return Err(invalid());
        }
    }
    Ok(result)
}
