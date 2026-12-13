include!("/candidate/answer.rs");

fn main() {
    for x in -4..=4 {
        for y in -4..=4 {
            println!("{}", repair(x, y));
        }
    }
}
