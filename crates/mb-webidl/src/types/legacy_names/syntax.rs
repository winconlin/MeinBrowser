use super::*;
pub(super) fn collect<'s>(
    index: &Index<'s>,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<BTreeMap<(usize, NodeId), Entry<'s>>, Error> {
    let mut result = BTreeMap::new();
    for &(source, root) in lists {
        let document = index.document(source).expect("Quelle");
        for attribute in document.extended_attributes(root) {
            let at = location(document, source, attribute);
            let mut pending = vec![attribute];
            let mut tokens = Vec::new();
            while let Some(id) = pending.pop() {
                work.spend(1, Some(&at))?;
                if let NodeKind::Token(kind) = document.node(id).expect("Attribut").kind {
                    let text = document.text(id).expect("Token");
                    if tokens.is_empty() && text != "LegacyWindowAlias" {
                        break;
                    }
                    tokens.push((kind, text, id));
                } else {
                    pending.extend(document.children(id).rev());
                }
            }
            if tokens.is_empty() {
                continue;
            }
            if result.contains_key(&(source, root)) {
                return Err(error(ErrorKind::LegacyAliasDuplicate, Some(&at)));
            }
            let invalid = || error(ErrorKind::LegacyAliasForm, Some(&at));
            if tokens.get(1).map(|t| t.1) != Some("=") {
                return Err(invalid());
            }
            let values = if tokens.len() == 3 {
                &tokens[2..3]
            } else if tokens.len() >= 5
                && tokens[2].1 == "("
                && tokens.last().expect("Token").1 == ")"
            {
                &tokens[3..tokens.len() - 1]
            } else {
                return Err(invalid());
            };
            if values.len() % 2 != 1 {
                return Err(invalid());
            }
            let mut aliases = Vec::new();
            for (n, &(kind, text, id)) in values.iter().enumerate() {
                work.spend(1 + text.len() as u64, Some(&at))?;
                if n % 2 == 0 {
                    if kind != lexer::Kind::Identifier {
                        return Err(invalid());
                    }
                    aliases.push(Alias {
                        name: text,
                        location: location(document, source, id),
                    });
                } else if text != "," {
                    return Err(invalid());
                }
            }
            result.insert(
                (source, root),
                Entry {
                    aliases,
                    location: at,
                },
            );
        }
    }
    Ok(result)
}
