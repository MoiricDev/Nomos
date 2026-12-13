//! Independent verification primitives. Never mount this crate or oracle data in candidates.
use serde_json::Value;

/// Boolean transitive closure, including the zero-length path.
pub fn closure(vertices: usize, edges: &[(usize, usize)]) -> Result<Vec<Vec<bool>>, String> {
    if vertices == 0 { return Err("empty graph".into()); }
    let mut reach = vec![vec![false; vertices]; vertices];
    for (v, row) in reach.iter_mut().enumerate() { row[v] = true; }
    let mut seen = std::collections::HashSet::new();
    for &(u, v) in edges {
        if u >= vertices || v >= vertices { return Err("edge out of range".into()); }
        if !seen.insert((u, v)) { return Err("duplicate edge".into()); }
        reach[u][v] = true;
    }
    for k in 0..vertices {
        for i in 0..vertices {
            for j in 0..vertices {
                reach[i][j] |= reach[i][k] && reach[k][j];
            }
        }
    }
    Ok(reach)
}

fn field<'a>(v: &'a Value, name: &str) -> Result<&'a Value, String> {
    v.get(name).ok_or_else(|| format!("missing {name}"))
}
fn word<'a>(v: &'a Value, name: &str) -> Result<&'a str, String> {
    field(v, name)?.as_str().ok_or_else(|| format!("invalid {name}"))
}
fn index(v: &Value, name: &str) -> Result<usize, String> {
    field(v, name)?.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| format!("invalid {name}"))
}
fn selection<'a>(op: &'a Value, choices: &'a Value, bits: &[u8], used: &mut [bool]) -> Result<&'a str, String> {
    if let Some(s) = op.get("fixed") {
        return s.as_str().ok_or("invalid fixed token".into());
    }
    let slot = index(op, "slot")?;
    let used_slot = used.get_mut(slot).ok_or("slot out of range")?;
    if *used_slot { return Err("repeated slot".into()); }
    *used_slot = true;
    choices.as_array().and_then(|a| a.get(slot)).and_then(Value::as_array)
        .filter(|a| a.len() == 2).and_then(|a| a.get(usize::from(bits[slot])))
        .and_then(Value::as_str).ok_or("invalid choice".into())
}
fn expr(v: &Value, choices: &Value, bits: &[u8], used: &mut [bool], x: i32, y: i32) -> Result<i32, String> {
    match word(v, "node")? {
        "x" => Ok(x), "y" => Ok(y),
        "literal" => field(v, "value")?.as_i64().and_then(|n| i32::try_from(n).ok()).ok_or("invalid literal".into()),
        "value_slot" => {
            let token = selection(v, choices, bits, used)?;
            match token { "x" => Ok(x), "y" => Ok(y), _ => token.parse::<i32>().map_err(|_| "invalid value token".into()) }
        },
        "binary" => {
            let token = selection(field(v, "op")?, choices, bits, used)?;
            let a = expr(field(v, "left")?, choices, bits, used, x, y)?;
            let b = expr(field(v, "right")?, choices, bits, used, x, y)?;
            match token {
                "+" => a.checked_add(b), "-" => a.checked_sub(b), "*" => a.checked_mul(b),
                "min" => Some(a.min(b)), "max" => Some(a.max(b)), _ => return Err("invalid binary op".into()),
            }.ok_or("i32 overflow".into())
        },
        "branch" => {
            let t = field(v, "test")?;
            let token = selection(field(t, "op")?, choices, bits, used)?;
            let a = expr(field(t, "left")?, choices, bits, used, x, y)?;
            let b = expr(field(t, "right")?, choices, bits, used, x, y)?;
            let pass = match token { "<" => a < b, "<=" => a <= b, "==" => a == b, "!=" => a != b, ">=" => a >= b, ">" => a > b, _ => return Err("invalid comparison".into()) };
            // Validate and evaluate both branches: bounded, total trees are required even when unselected.
            let yes = expr(field(v, "then")?, choices, bits, used, x, y)?;
            let no = expr(field(v, "else")?, choices, bits, used, x, y)?;
            Ok(if pass { yes } else { no })
        },
        _ => Err("invalid AST node".into()),
    }
}

/// Evaluate one public typed tree; invalid slots and arithmetic overflow are errors.
pub fn evaluate(case: &Value, bits: &str, x: i32, y: i32) -> Result<i32, String> {
    let choices = field(case, "choices")?;
    let n = choices.as_array().ok_or("invalid choices")?.len();
    if bits.len() != n || !bits.bytes().all(|b| b == b'0' || b == b'1') { return Err("invalid assignment".into()); }
    let bits: Vec<u8> = bits.bytes().map(|b| b - b'0').collect();
    let mut used = vec![false; n];
    let answer = expr(field(case, "ast")?, choices, &bits, &mut used, x, y)?;
    if used.iter().any(|v| !v) { return Err("unused slot".into()); }
    Ok(answer)
}

/// Domain order: x outer, y inner, both inclusive −4 through 4.
pub fn domain(case: &Value, bits: &str) -> Result<Vec<i32>, String> {
    let mut values = Vec::with_capacity(81);
    for x in -4..=4 { for y in -4..=4 { values.push(evaluate(case, bits, x, y)?); } }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn closure_handles_switch_cycles_and_zero_length() {
        let positive = closure(6, &[(0,1),(1,2),(2,5),(3,4)]).unwrap();
        let negative = closure(6, &[(0,1),(1,4),(2,5),(3,2)]).unwrap();
        assert!(positive[0][5]);
        assert!(!negative[0][5]);
        assert!(closure(1, &[]).unwrap()[0][0]);
        assert!(closure(2, &[(0,0),(0,0)]).is_err());
        assert!(closure(2, &[(1,2)]).is_err());
    }
    #[test]
    fn repair_semantics_and_negative_controls() {
        let case = json!({"choices":[["+","-"],["x","y"]],"ast":{
            "node":"binary","op":{"slot":0},"left":{"node":"value_slot","slot":1},"right":{"node":"y"}
        }});
        assert_eq!(evaluate(&case, "00", 1, 3).unwrap(), 4);
        assert_eq!(evaluate(&case, "10", 1, 3).unwrap(), -2);
        assert_eq!(evaluate(&case, "01", 1, 3).unwrap(), 6);
        assert_eq!(domain(&case, "00").unwrap().len(), 81);
        assert!(evaluate(&case, "0", 1, 3).is_err());
        assert!(evaluate(&case, "02", 1, 3).is_err());
    }
    #[test]
    fn conditional_and_checked_arithmetic() {
        let case = json!({"choices":[["<",">="]],"ast":{"node":"branch",
            "test":{"op":{"slot":0},"left":{"node":"x"},"right":{"node":"y"}},
            "then":{"node":"literal","value":1},"else":{"node":"literal","value":-1}}});
        assert_eq!(evaluate(&case, "0", -1, 2).unwrap(), 1);
        assert_eq!(evaluate(&case, "1", -1, 2).unwrap(), -1);
        let over = json!({"choices":[],"ast":{"node":"binary","op":{"fixed":"*"},"left":{"node":"literal","value":2147483647},"right":{"node":"literal","value":2}}});
        assert!(evaluate(&over, "", 0, 0).is_err());
    }
}

/// All-pairs shortest directed path lengths via min-plus closure.
pub fn shortest_paths(vertices: usize, edges: &[(usize, usize)]) -> Result<Vec<Vec<Option<usize>>>, String> {
    // Validate ranges and duplicate edges independently of the distance update.
    closure(vertices, edges)?;
    let mut d = vec![vec![None; vertices]; vertices];
    for (v, row) in d.iter_mut().enumerate() { row[v] = Some(0); }
    for &(a, b) in edges { if a != b { d[a][b] = Some(1); } }
    for k in 0..vertices {
        for i in 0..vertices {
            for j in 0..vertices {
                if let (Some(a), Some(b)) = (d[i][k], d[k][j]) {
                    let candidate = a + b;
                    if d[i][j].is_none_or(|old| candidate < old) { d[i][j] = Some(candidate); }
                }
            }
        }
    }
    Ok(d)
}

/// Each module is [entry, left, right, join]. Both forks must be on a
/// directed source-to-target walk and modules must be serially connected.
pub fn topology_connected(vertices: usize, edges: &[(usize, usize)], source: usize, target: usize,
                          modules: &[[usize; 4]]) -> Result<bool, String> {
    if source >= vertices || target >= vertices || modules.len() != 2 { return Ok(false); }
    let r = closure(vertices, edges)?;
    let es: std::collections::HashSet<_> = edges.iter().copied().collect();
    for &[entry, left, right, join] in modules {
        if [entry, left, right, join].iter().any(|&v| v >= vertices)
            || std::collections::HashSet::from([entry, left, right, join]).len() != 4 { return Ok(false); }
        if !r[source][entry] || !r[join][target]
            || !es.contains(&(entry, left)) || !es.contains(&(entry, right))
            || !es.contains(&(left, join)) || !es.contains(&(right, join)) { return Ok(false); }
    }
    Ok(r[modules[0][3]][modules[1][0]])
}

#[cfg(test)]
mod topology_tests {
    use super::*;
    #[test]
    fn detects_detached_forks() {
        let modules = [[1,2,3,4], [5,6,7,8]];
        let mut edges = vec![(0,1),(1,2),(1,3),(2,4),(3,4),(4,5),
                             (5,6),(5,7),(6,8),(7,8),(8,9),(0,9)];
        assert!(topology_connected(10, &edges, 0, 9, &modules).unwrap());
        assert_eq!(shortest_paths(10, &edges).unwrap()[0][9], Some(1));
        edges.retain(|&e| e != (4,5));
        assert!(!topology_connected(10, &edges, 0, 9, &modules).unwrap());
    }
}

/// Exact rooted directed-graph isomorphism, with degree partitions and
/// adjacency-consistency pruning. For campaign-size simple graphs only.
pub fn rooted_isomorphic(n: usize, a: &[(usize,usize)], asrc: usize, adst: usize,
                         b: &[(usize,usize)], bsrc: usize, bdst: usize) -> Result<bool, String> {
    if asrc >= n || adst >= n || bsrc >= n || bdst >= n || (asrc == adst) != (bsrc == bdst) { return Ok(false); }
    closure(n, a)?; closure(n, b)?;
    if a.len() != b.len() { return Ok(false); }
    let mut aa = vec![vec![false; n]; n];
    let mut bb = aa.clone();
    for &(u,v) in a { aa[u][v] = true; }
    for &(u,v) in b { bb[u][v] = true; }
    let signature = |m: &Vec<Vec<bool>>, i: usize| -> (usize,usize,bool) {
        (m[i].iter().filter(|&&x| x).count(), m.iter().filter(|row| row[i]).count(), m[i][i])
    };
    let mut candidates = vec![Vec::new(); n];
    for u in 0..n { for v in 0..n {
        if signature(&aa,u) == signature(&bb,v) && (u == asrc) == (v == bsrc) && (u == adst) == (v == bdst) {
            candidates[u].push(v);
        }
    }}
    if candidates.iter().any(Vec::is_empty) { return Ok(false); }
    fn search(a: &[Vec<bool>], b: &[Vec<bool>], cand: &[Vec<usize>], map: &mut [Option<usize>], used: &mut [bool], done: usize) -> bool {
        if done == map.len() { return true; }
        let u = (0..map.len()).filter(|&i| map[i].is_none())
            .min_by_key(|&i| cand[i].iter().filter(|&&v| !used[v]).count()).unwrap();
        for &v in &cand[u] {
            if used[v] || (0..map.len()).any(|i| map[i].is_some_and(|j| a[u][i] != b[v][j] || a[i][u] != b[j][v])) { continue; }
            map[u] = Some(v); used[v] = true;
            if search(a,b,cand,map,used,done+1) { return true; }
            map[u] = None; used[v] = false;
        }
        false
    }
    Ok(search(&aa,&bb,&candidates,&mut vec![None;n],&mut vec![false;n],0))
}

#[cfg(test)]
mod isomorphism_tests {
    use super::*;
    #[test]
    fn checks_relabeling_and_endpoint_direction() {
        let a = [(0,1),(1,2),(2,0),(2,3)];
        let b = [(2,0),(0,3),(3,2),(3,1)];
        assert!(rooted_isomorphic(4,&a,0,3,&b,2,1).unwrap());
        assert!(!rooted_isomorphic(4,&a,0,3,&b,1,2).unwrap());
        assert!(!rooted_isomorphic(4,&a,0,3,&[(2,0),(0,3),(3,2),(1,3)],2,1).unwrap());
    }
}

/// Check explicit simple source-to-target paths cover both arms of each serial module.
pub fn topology_witnesses(vertices: usize, edges: &[(usize,usize)], source: usize, target: usize,
                          modules: &[[usize;4]], paths: &[Vec<usize>]) -> Result<bool, String> {
    if !topology_connected(vertices, edges, source, target, modules)? { return Ok(false); }
    let es: std::collections::HashSet<_> = edges.iter().copied().collect();
    let mut coverage = vec![[false;2]; modules.len()];
    for p in paths {
        if p.first() != Some(&source) || p.last() != Some(&target)
            || p.iter().any(|&v| v >= vertices)
            || p.iter().copied().collect::<std::collections::HashSet<_>>().len() != p.len()
            || p.windows(2).any(|w| !es.contains(&(w[0], w[1]))) { return Ok(false); }
        let mut last = 0usize;
        for (j, &[entry,left,right,join]) in modules.iter().enumerate() {
            let found = p.windows(3).enumerate().find(|(i,w)| *i >= last && w[0] == entry && w[2] == join && (w[1] == left || w[1] == right));
            let Some((at, triple)) = found else { return Ok(false); };
            coverage[j][usize::from(triple[1] == right)] = true;
            last = at + 2;
        }
    }
    Ok(coverage.iter().all(|c| c[0] && c[1]))
}

#[cfg(test)]
mod witness_tests {
    use super::*;
    #[test]
    fn requires_simple_paths_covering_both_branches() {
        let edges = [(0,1),(1,2),(1,3),(2,4),(3,4),(4,5),
                     (5,6),(5,7),(6,8),(7,8),(8,9)];
        let modules = [[1,2,3,4],[5,6,7,8]];
        let left = vec![0,1,2,4,5,6,8,9];
        let right = vec![0,1,3,4,5,7,8,9];
        assert!(!topology_witnesses(10,&edges,0,9,&modules,&[left.clone()]).unwrap());
        assert!(topology_witnesses(10,&edges,0,9,&modules,&[left,right]).unwrap());
    }
}
