use phase1_math::*;
fn main(){
    println!("# w\tm\twidth_penalty\teffective_median_input_ml\tms");
    let ms_list:[u128;9]=[0,27230,100000,272300,300000,1000000,5000000,16777216,33554432];
    let _=&ms_list;
    // width_penalty over (m, w) pairs, w in [m, 2m] plus below-m, and the cap
    let mut ms:Vec<u128>=vec![27230,27231,54460,100000,272300,272301,300000,1000000,5000000,16777216,33554432];
    ms.sort();
    for &m in &ms { for k in 0..=20u128 { let w = m*k/10 + (k%3); if w> 2*m {continue;} println!("W\t{}\t{}\t{}",w,m,width_penalty(w,m)); } }
    // effective_median over (ml, ms)
    for &ml in &[27230u128,50000,272300,1000000] { for &s in &[0u128,27230,100000,500000,3000000,9000000,40000000] { println!("E\t{}\t{}\t{}",ml,s,effective_median(ml.max(MEDIAN_FLOOR_BYTES),s)); } }
    // monero_median on small windows
    for xs in [vec![1u128,2,3,4],vec![5,1,9],vec![0,0,100,100],vec![0,0,0,100,100]] { println!("M\t{:?}\t{}",xs,monero_median(&xs)); }
}
