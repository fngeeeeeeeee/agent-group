use super::*;

pub(super) fn resolve_name(job: &ChatStart, name: &str) -> Result<String, String> {
    if let Some(m) = job
        .members
        .iter()
        .find(|m| m.name.eq_ignore_ascii_case(name))
    {
        return Ok(m.name.clone());
    }
    let matches: Vec<_> = job
        .members
        .iter()
        .filter(|m| crate::config::alias(m.cli).eq_ignore_ascii_case(name))
        .map(|m| m.name.clone())
        .collect();
    match matches.len() {
        0 => Ok(name.into()),
        1 => Ok(matches[0].clone()),
        _ => Err(format!(
            "@{name} 对应多个成员，请指定 @{}",
            matches.join("、@")
        )),
    }
}

pub(super) fn route_reply(
    job: &ChatStart,
    sender: &str,
    answer: &str,
    members: &[mention::Member],
) -> Result<mention::Routing, String> {
    let routed = match mention::extract_target(answer) {
        Some(name) => format!("@{}", resolve_name(job, &name)?),
        None => answer.to_owned(),
    };
    Ok(mention::route(sender, &routed, members))
}
