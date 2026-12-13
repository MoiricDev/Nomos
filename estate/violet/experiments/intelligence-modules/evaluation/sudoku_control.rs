use std::io::{self, BufRead};
use std::time::Instant;

fn field<'a>(s: &'a str, name: &str) -> &'a str {
    let marker = format!("\"{name}\":\"");
    let tail = s.split_once(&marker).expect("missing field").1;
    tail.split_once('"').expect("unterminated field").0
}
fn search(board: &mut [u8; 81], count: &mut u8, first: &mut [u8; 81]) {
    if *count >= 2 { return; }
    let mut best = None;
    let mut best_mask = 0u16;
    let mut best_count = 10;
    for i in 0..81 {
        if board[i] != 0 { continue; }
        let (row, col) = (i / 9, i % 9);
        let mut used = 0u16;
        for j in 0..9 {
            for k in [row * 9 + j, j * 9 + col, (row / 3 * 3 + j / 3) * 9 + col / 3 * 3 + j % 3] {
                used |= 1 << board[k];
            }
        }
        let mask = 0x3fe & !used;
        let n = mask.count_ones();
        if n == 0 { return; }
        if n < best_count { best = Some(i); best_mask = mask; best_count = n; }
    }
    if let Some(i) = best {
        for digit in 1..=9 {
            if best_mask & (1 << digit) != 0 {
                board[i] = digit;
                search(board, count, first);
                board[i] = 0;
                if *count >= 2 { break; }
            }
        }
    } else {
        *count += 1;
        if *count == 1 { *first = *board; }
    }
}
fn main() {
    for line in io::stdin().lock().lines() {
        let line = line.expect("read");
        let id = field(&line, "id");
        let cells = field(&line, "cells");
        assert!(cells.len() == 81 && cells.bytes().all(|x| x.is_ascii_digit()));
        let mut board = [0u8; 81];
        for (i, x) in cells.bytes().enumerate() { board[i] = x - b'0'; }
        let mut first = [0u8; 81];
        let mut count = 0;
        let started = Instant::now();
        search(&mut board, &mut count, &mut first);
        let elapsed_us = started.elapsed().as_micros();
        let result: String = first.iter().map(|x| char::from(b'0' + x)).collect();
        println!("{{\"id\":\"{id}\",\"prediction\":{{\"kind\":\"sudoku_solution\",\"cells\":\"{result}\"}},\"solutions_seen_capped_at_2\":{count},\"solve_us\":{elapsed_us}}}");
    }
}
