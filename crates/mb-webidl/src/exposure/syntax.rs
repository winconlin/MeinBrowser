use super::*;
pub(super) fn collect(
    index: &Index<'_>,
    types: &Types,
    plan: &mut Exposure,
    work: &Work<'_>,
) -> Result<BTreeMap<Key, Entry>, Error> {
    let names: BTreeMap<_, _> = types
        .globals()
        .enumerate()
        .map(|(n, (name, _))| (name, n as u32))
        .collect();
    work.spend(names.len() as u64, None)?;
    let mut result: BTreeMap<Key, Entry> = BTreeMap::new();
    for source in 0..index.sources() {
        let document = index.document(source).expect("Quelle");
        for (root, node) in document.nodes() {
            work.spend(1, None)?;
            if node.kind != NodeKind::Production("ExtendedAttributeList") {
                continue;
            }
            let mut list = root;
            while let Some(attribute) = child(document, list, "ExtendedAttribute") {
                let at = location(document, source, attribute);
                let mut pending = vec![attribute];
                let mut tokens = Vec::new();
                while let Some(id) = pending.pop() {
                    work.spend(1, Some(&at))?;
                    if let NodeKind::Token(kind) = document.node(id).expect("Attribut").kind {
                        let text = document.text(id).expect("Token");
                        if tokens.is_empty() && text != "Exposed" {
                            break;
                        }
                        tokens.push((kind, text));
                    } else {
                        pending.extend(document.children(id).rev());
                    }
                }
                if !tokens.is_empty() {
                    let set = parse(&tokens, &names, plan, work, &at)?;
                    if let Some(previous) = result.get(&(source, root)) {
                        if !equal(plan, previous.set, set, work, &at)? {
                            return Err(error(ErrorKind::ConflictingAttributes, Some(&at)));
                        }
                    } else {
                        result.insert((source, root), Entry { set, location: at });
                    }
                }
                list = child(document, list, "ExtendedAttributes").expect("Rest");
            }
        }
    }
    Ok(result)
}
fn parse(
    tokens: &[(lexer::Kind, &str)],
    names: &BTreeMap<&str, u32>,
    plan: &mut Exposure,
    work: &Work<'_>,
    at: &Location,
) -> Result<SetId, Error> {
    let invalid = || error(ErrorKind::Form, Some(at));
    if tokens.get(1).map(|t| t.1) != Some("=") {
        return Err(invalid());
    }
    if tokens.len() == 3 && tokens[2].1 == "*" {
        return Ok(SetId(0));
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
    work.reserve(plan.sets.len(), 1, work.limits.sets, Limit::Sets, Some(at))?;
    let mut ids = BTreeSet::new();
    for (n, &(kind, text)) in values.iter().enumerate() {
        work.spend(1 + text.len() as u64, Some(at))?;
        if n % 2 == 0 {
            if kind != lexer::Kind::Identifier {
                return Err(invalid());
            }
            let id = *names
                .get(text)
                .ok_or_else(|| error(ErrorKind::UnknownGlobal, Some(at)))?;
            plan.references = work.reserve(
                plan.references,
                1,
                work.limits.references,
                Limit::References,
                Some(at),
            )?;
            if !ids.insert(id) {
                return Err(error(ErrorKind::DuplicateName, Some(at)));
            }
        } else if text != "," {
            return Err(invalid());
        }
    }
    let id = SetId(plan.sets.len());
    plan.sets.push(Some(ids.into_iter().collect()));
    Ok(id)
}
