use crate::constants::{MAX_RULE_ENTRIES, MIN_RULE_PREFIX_LENGTH};
use crate::protocol::{Ipv4Network, RuleList, RuleProblem, RuleRefusal};

/// Checks the exception rules against what the rules allow: at most `MAX_RULE_ENTRIES` entries in
/// a list, each one a network that can be routed to, with a prefix of at least
/// `MIN_RULE_PREFIX_LENGTH` bits and no bits set after it, and sharing no address with another
/// entry of its list.
///
/// # Errors
///
/// Returns the first entry that breaks a rule, the networks' before the targets'.
pub fn check_exception_rules(
    networks: &[Ipv4Network],
    targets: &[Ipv4Network],
) -> Result<(), RuleRefusal> {
    check_list(RuleList::Networks, networks)?;
    check_list(RuleList::Targets, targets)
}

/// What is wrong with one entry of the exception rules on its own, if anything.
#[must_use]
pub fn entry_problem(entry: &Ipv4Network) -> Option<RuleProblem> {
    let first = entry.address().octets()[0];
    if entry.prefix_length() < MIN_RULE_PREFIX_LENGTH {
        Some(RuleProblem::PrefixTooShort)
    } else if first == 0 || first == 127 || first >= 224 {
        Some(RuleProblem::Unroutable)
    } else if !entry.is_clean() {
        Some(RuleProblem::HostBitsSet)
    } else {
        None
    }
}

fn check_list(list: RuleList, entries: &[Ipv4Network]) -> Result<(), RuleRefusal> {
    let refusal = |index, problem| RuleRefusal {
        list,
        index,
        problem,
    };
    if entries.len() > MAX_RULE_ENTRIES {
        return Err(refusal(MAX_RULE_ENTRIES, RuleProblem::TooMany));
    }
    for (index, entry) in entries.iter().enumerate() {
        if let Some(problem) = entry_problem(entry) {
            return Err(refusal(index, problem));
        }
        if entries[..index]
            .iter()
            .any(|earlier| earlier.overlaps(entry))
        {
            return Err(refusal(index, RuleProblem::Overlapping));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
