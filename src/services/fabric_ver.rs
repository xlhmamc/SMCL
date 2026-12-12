//! Fabric 版本谓词语义（`fabric.mod.json` 的 depends 约束）。
//!
//! 支持 `1.20.1`、`1.20.x`、`*`、`>=0.16.10`、`~0.16.10`、`^0.16.10`、
//! 空格表示 AND、`||` 表示 OR。

pub fn satisfies(version: &str, constraint: &str) -> bool {
    if version.trim().is_empty() {
        return false;
    }
    if constraint.trim().is_empty() {
        return true;
    }
    for clause in constraint.split("||") {
        let normalized = clause.replace(',', " ");
        let predicates: Vec<&str> = normalized
            .split_whitespace()
            .filter(|p| !p.is_empty())
            .collect();
        if predicates.is_empty() {
            continue;
        }
        if predicates.iter().all(|p| eval(version, p)) {
            return true;
        }
    }
    false
}

fn is_wildcard(text: &str) -> bool {
    text.split('.')
        .any(|p| p == "*" || p.eq_ignore_ascii_case("x"))
}

fn parse(text: &str) -> Option<(Vec<u32>, Option<String>, usize)> {
    let mut value = text.trim().to_owned();
    if let Some(idx) = value.find('+') {
        value.truncate(idx);
    }
    if value.ends_with('-') {
        value.pop();
    }
    if value.is_empty() {
        return None;
    }
    let mut pre = None;
    if let Some(idx) = value.find('-') {
        pre = Some(value[idx + 1..].to_owned());
        value.truncate(idx);
    }
    let mut core = vec![0u32; 3];
    let mut specified = 0usize;
    for (i, part) in value.split('.').enumerate().take(3) {
        let part = part.trim();
        if part.is_empty() {
            return None;
        }
        if part == "*" || part.eq_ignore_ascii_case("x") {
            break;
        }
        core[i] = part.parse().ok()?;
        specified = i + 1;
    }
    if specified == 0 {
        return None;
    }
    Some((core, pre, specified))
}

pub fn compare(left: &str, right: &str) -> i32 {
    let l = parse(left).unwrap_or((vec![0, 0, 0], None, 0));
    let r = parse(right).unwrap_or((vec![0, 0, 0], None, 0));
    for i in 0..3 {
        if l.0[i] != r.0[i] {
            return if l.0[i] > r.0[i] { 1 } else { -1 };
        }
    }
    let l_pre = l.1.filter(|p| !p.is_empty());
    let r_pre = r.1.filter(|p| !p.is_empty());
    match (l_pre, r_pre) {
        (None, None) => 0,
        (None, Some(_)) => 1,
        (Some(_), None) => -1,
        (Some(a), Some(b)) => match a.cmp(&b) {
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
            std::cmp::Ordering::Less => -1,
        },
    }
}

fn eval(version: &str, predicate: &str) -> bool {
    let predicate = predicate.trim();
    if predicate.is_empty() || predicate == "*" || predicate.eq_ignore_ascii_case("x") {
        return true;
    }
    let mut op = "=";
    let mut rest = predicate;
    for candidate in [">=", "<=", ">", "<", "=", "~", "^"] {
        if let Some(stripped) = predicate.strip_prefix(candidate) {
            op = candidate;
            rest = stripped.trim();
            break;
        }
    }
    let Some((target, _, _)) = parse(rest) else {
        return false;
    };
    let Some((value, _, _)) = parse(version) else {
        return false;
    };
    let wildcard = is_wildcard(rest);

    if op == "=" {
        if wildcard {
            let parts: Vec<&str> = rest.split('.').collect();
            for (i, part) in parts.iter().enumerate().take(3) {
                if part.eq_ignore_ascii_case("x") || *part == "*" {
                    break;
                }
                let Ok(n) = part.parse::<u32>() else {
                    return false;
                };
                if value[i] != n {
                    return false;
                }
            }
            return true;
        }
        return compare(version, rest) == 0;
    }

    let cmp = compare(version, rest);
    match op {
        ">=" => cmp >= 0,
        ">" => cmp > 0,
        "<=" => cmp <= 0,
        "<" => cmp < 0,
        "~" => cmp >= 0 && value[0] == target[0] && value[1] == target[1],
        "^" => cmp >= 0 && value[0] == target[0],
        _ => false,
    }
}
