// Freeze the matched candidate selections without reading reference answers.
use std::collections::VecDeque;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

const WIDTH: usize = 30;
const SIZE: usize = WIDTH * WIDTH;

fn neighbors(index: usize) -> impl Iterator<Item = usize> {
    let (y, x) = (index / WIDTH, index % WIDTH);
    [
        (y > 0).then(|| index - WIDTH),
        (x > 0).then(|| index - 1),
        (x < WIDTH - 1).then(|| index + 1),
        (y < WIDTH - 1).then(|| index + WIDTH),
    ]
    .into_iter()
    .flatten()
}

fn endpoint(board: &[u8], token: u8) -> usize {
    board.iter().position(|&cell| cell == token).unwrap()
}

fn eligible(board: &[u8], grid: &[u8]) -> bool {
    if grid.len() != SIZE
        || board
            .iter()
            .zip(grid)
            .any(|(&input, &output)| input != output && (input != b'2' || output != b'5'))
    {
        return false;
    }
    let marked = |i: usize| matches!(grid[i], b'3' | b'4' | b'5');
    let mut remaining = grid
        .iter()
        .filter(|&&t| matches!(t, b'3' | b'4' | b'5'))
        .count();
    let mut cell = endpoint(board, b'3');
    let mut previous = None;
    while remaining > 0 {
        remaining -= 1;
        let mut next = neighbors(cell).filter(|&i| Some(i) != previous && marked(i));
        if grid[cell] == b'4' {
            return remaining == 0 && next.next().is_none();
        }
        if let Some(successor) = next.next()
            && next.next().is_none()
        {
            previous = Some(cell);
            cell = successor;
        } else {
            return false;
        }
    }
    false
}

fn solve(board: &[u8]) -> io::Result<String> {
    let start = endpoint(board, b'3');
    let goal = endpoint(board, b'4');
    let mut parent = [None; SIZE];
    parent[start] = Some(start);
    let mut work = VecDeque::from([start]);
    while let Some(cell) = work.pop_front() {
        if cell == goal {
            let mut marked = board.to_vec();
            let mut cursor = cell;
            while let Some(next) = parent[cursor] {
                if next == start {
                    return Ok(String::from_utf8(marked).expect("validated board alphabet"));
                }
                marked[next] = b'5';
                cursor = next;
            }
        }
        for next in neighbors(cell) {
            if parent[next].is_none() && board[next] != b'1' {
                parent[next] = Some(cell);
                work.push_back(next);
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "unreachable goal",
    ))
}

fn rows(input: &str, fields: usize) -> io::Result<Vec<Vec<&str>>> {
    let rows: Vec<_> = input
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .collect();
    if rows.len() != 12 || rows.iter().any(|row| row.len() != fields) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected test framing",
        ));
    }
    Ok(rows)
}

fn one_based(index: Option<usize>) -> usize {
    index.map_or(0, |i| i + 1)
}

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(std::env::args_os().nth(1).ok_or("missing run directory")?);
    let cases = fs::read_to_string(root.join("cases.tsv"))?;
    let proposals = fs::read_to_string(root.join("hrm.tsv"))?;
    let energies = fs::read_to_string(root.join("ebr.tsv"))?;
    let selections = select(&cases, &proposals, &energies)?;
    let output = root.join("selections.tsv");
    write_frozen(&output, selections.as_bytes())?;
    Ok(())
}

fn select(cases: &str, proposals: &str, energies: &str) -> Result<String, Box<dyn Error>> {
    let cases = rows(cases, 2)?;
    let proposals = rows(proposals, 5)?;
    let energies = rows(energies, 5)?;
    let mut selections = Vec::new();

    for ((case, proposals), energies) in cases.iter().zip(proposals).zip(energies) {
        let id = case[0];
        let board = case[1].as_bytes();
        if id != proposals[0]
            || id != energies[0]
            || board.len() != SIZE
            || board.iter().any(|&byte| !(b'1'..=b'4').contains(&byte))
            || board.iter().filter(|&&byte| byte == b'3').count() != 1
            || board.iter().filter(|&&byte| byte == b'4').count() != 1
        {
            return Err("case, proposal or energy framing mismatch".into());
        }
        let scores = energies[1..]
            .iter()
            .map(|text| text.parse::<f64>())
            .collect::<Result<Vec<_>, _>>()?;
        if scores.iter().any(|score| !score.is_finite()) {
            return Err("non-finite energy".into());
        }
        let legal: Vec<_> = proposals[1..]
            .iter()
            .map(|grid| eligible(board, grid.as_bytes()))
            .collect();
        let lowest_energy = (0..4).min_by(|&a, &b| scores[a].partial_cmp(&scores[b]).unwrap());
        let rule = legal.iter().rposition(|&valid| valid);
        let gated_energy = (0..4)
            .rev()
            .filter(|&i| legal[i])
            .min_by(|&a, &b| scores[a].partial_cmp(&scores[b]).unwrap());
        writeln!(
            selections,
            "{id}\t4\t{}\t{}\t{}\t{}",
            one_based(lowest_energy),
            one_based(rule),
            one_based(gated_energy),
            solve(board)?
        )?;
    }
    Ok(String::from_utf8(selections)?)
}

fn write_frozen(path: &Path, content: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut file = BufWriter::new(File::options().write(true).create_new(true).open(path)?);
    file.write_all(content)?;
    file.flush()?;
    file.get_ref()
        .set_permissions(fs::Permissions::from_mode(0o400))
}
