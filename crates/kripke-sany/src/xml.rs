//! Navigating the XML tree: required and optional children, their text,
//! and line numbers for errors.

use roxmltree::Node;

use crate::error::SanyError;

/// The line of a node in the XML, for errors.
pub(crate) fn line(node: Node<'_, '_>) -> u32 {
    node.document().text_pos_at(node.range().start).row
}

/// The element children of a node, skipping text and comments.
pub(crate) fn elements<'a, 'input>(
    node: Node<'a, 'input>,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(Node::is_element)
}

/// The first child element named `name`, if any.
pub(crate) fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    elements(node).find(|c| c.has_tag_name(name))
}

/// The first child element named `name`, which the schema requires.
pub(crate) fn need<'a, 'input>(
    node: Node<'a, 'input>,
    name: &'static str,
) -> Result<Node<'a, 'input>, SanyError> {
    child(node, name).ok_or_else(|| SanyError::Missing {
        element: name,
        parent: node.tag_name().name().to_owned(),
        line: line(node),
    })
}

/// The first child element of a node, which the schema requires.
pub(crate) fn first<'a, 'input>(
    node: Node<'a, 'input>,
    what: &'static str,
) -> Result<Node<'a, 'input>, SanyError> {
    elements(node).next().ok_or_else(|| SanyError::Missing {
        element: what,
        parent: node.tag_name().name().to_owned(),
        line: line(node),
    })
}

/// The text of an element, empty when it has none.
pub(crate) fn text<'a>(node: Node<'a, '_>) -> &'a str {
    node.text().unwrap_or("")
}

/// The text of the required child `name`.
pub(crate) fn need_text<'a>(node: Node<'a, '_>, name: &'static str) -> Result<&'a str, SanyError> {
    Ok(text(need(node, name)?))
}

/// The required child `name`, parsed as a number.
pub(crate) fn need_number<T: std::str::FromStr>(
    node: Node<'_, '_>,
    name: &'static str,
) -> Result<T, SanyError> {
    let child = need(node, name)?;
    let text = text(child).trim();
    text.parse().map_err(|_| SanyError::Invalid {
        what: name,
        text: text.to_owned(),
        line: line(child),
    })
}

/// The UID inside a reference element such as `<OpDeclNodeRef>`.
pub(crate) fn uid(reference: Node<'_, '_>) -> Result<u64, SanyError> {
    need_number(reference, "UID")
}
