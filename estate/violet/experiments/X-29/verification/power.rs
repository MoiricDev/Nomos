fn comb(n:u32,k:u32)->f64 {(0..k).fold(1.0,|a,i|a*f64::from(n-i)/f64::from(i+1))}
fn main(){for n in [10u32,16] {let mut p=0.0;for m in 0..=n{for w in 0..=m{let tail=(w..=m).map(|j|comb(m,j)*0.5f64.powi(m as i32)).sum::<f64>();if tail<=0.05/3.0{p+=comb(n,m)*0.75f64.powi(m as i32)*0.25f64.powi((n-m) as i32)*comb(m,w)*0.70f64.powi(w as i32)*0.30f64.powi((m-w) as i32);}}}println!("{n} {p:.12}");}}
