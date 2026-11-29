use super::*;
pub(super) fn collect<'s>(
    index: &Index<'s>,
    lists: &[(usize, NodeId)],
    work: &Work<'_>,
) -> Result<BTreeMap<Key, Forward<'s>>, Error> {
    let mut result: BTreeMap<Key, Forward<'s>> = BTreeMap::new();
    for &(source, root) in lists {
        let document = index.document(source).expect("Quelle");
        let mut list = root;
        while let Some(attribute) = child(document, list, "ExtendedAttribute") {
            let at = location(document, source, attribute);
            work.spend(1, Some(&at))?;
            if let Some(name) = argument(document, attribute, &at, work)? {
                if let Some(previous) = result.get(&(source, root)) {
                    if previous.name != name {
                        return Err(error(ErrorKind::ForwardDuplicate, Some(&at)));
                    }
                } else {
                    result.insert((source, root), Forward { name, location: at });
                }
            }
            list = child(document, list, "ExtendedAttributes").expect("Attributrest");
        }
    }
    Ok(result)
}
fn argument<'s>(
    document: &Document<'s>,
    root: NodeId,
    at: &Location,
    work: &Work<'_>,
) -> Result<Option<&'s str>, Error> {
    let mut pending = vec![root];
    let mut count = 0;
    let mut name = None;
    while let Some(id) = pending.pop() {
        work.spend(1, Some(at))?;
        if let NodeKind::Token(kind) = document.node(id).expect("Attributknoten").kind {
            let text = document.text(id).expect("Token");
            match count {
                0 if text != "PutForwards" => return Ok(None),
                0 => {}
                1 if text == "=" => {}
                2 if kind == lexer::Kind::Identifier => {
                    work.spend(text.len() as u64, Some(at))?;
                    name = Some(text);
                }
                _ => return Err(error(ErrorKind::ForwardForm, Some(at))),
            }
            count += 1;
        } else {
            pending.extend(document.children(id).rev());
        }
    }
    if count == 3 {
        Ok(name)
    } else {
        Err(error(ErrorKind::ForwardForm, Some(at)))
    }
}
