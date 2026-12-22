//! Story 1.8 scratch driver: a real RandomX (light-mode) solo miner that talks to the Tari
//! merge-mining proxy exactly the way xmrig does in daemon mode. It is NOT part of AGC.
//! usage: agc_mm_driver <proxy_url> <monero_addr> <threads> <event_log>
use randomx_rs::{RandomXCache, RandomXFlag, RandomXVM};
use serde_json::{json, Value};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Tpl {
    id: u64,
    hashing_blob: Vec<u8>,
    template_blob: String,
    seed: Vec<u8>,
    difficulty: u64,
    height: u64,
}

fn now_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}

fn rpc(url: &str, method: &str, params: Value) -> Result<Value, String> {
    let body = json!({"jsonrpc":"2.0","id":"0","method":method,"params":params});
    let resp = ureq::post(&format!("{}/json_rpc", url))
        .timeout(Duration::from_secs(20))
        .send_json(body)
        .map_err(|e| e.to_string())?;
    resp.into_json::<Value>().map_err(|e| e.to_string())
}

/// Monero's check: hash (little-endian 256-bit) * difficulty < 2^256.
fn meets(hash: &[u8], diff: u64) -> bool {
    let mut limbs = [0u64; 4];
    for i in 0..4 {
        limbs[i] = u64::from_le_bytes(hash[i * 8..i * 8 + 8].try_into().unwrap());
    }
    let mut carry: u128 = 0;
    for l in limbs.iter() {
        carry = (((*l as u128) * (diff as u128)) + carry) >> 64;
    }
    carry == 0
}

fn fetch(url: &str, addr: &str, id: u64) -> Result<Tpl, String> {
    let v = rpc(url, "get_block_template", json!({"wallet_address": addr, "reserve_size": 60}))?;
    let r = &v["result"];
    if r.is_null() {
        return Err(format!("no result: {}", v));
    }
    Ok(Tpl {
        id,
        hashing_blob: hex::decode(r["blockhashing_blob"].as_str().ok_or("no hashing blob")?).map_err(|e| e.to_string())?,
        template_blob: r["blocktemplate_blob"].as_str().ok_or("no template blob")?.to_string(),
        seed: hex::decode(r["seed_hash"].as_str().ok_or("no seed")?).map_err(|e| e.to_string())?,
        difficulty: r["difficulty"].as_u64().ok_or("no difficulty")?,
        height: r["height"].as_u64().unwrap_or(0),
    })
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let url = a[1].clone();
    let addr = a[2].clone();
    let threads: usize = a[3].parse().unwrap();
    let log = Arc::new(Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(&a[4]).unwrap()));
    let refresh = Duration::from_millis(std::env::var("REFRESH_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(2000));

    let mut counter = 0u64;
    let first = loop {
        match fetch(&url, &addr, counter) {
            Ok(t) => break t,
            Err(e) => {
                eprintln!("waiting for proxy: {}", e);
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    };
    let cur: Arc<RwLock<Arc<Tpl>>> = Arc::new(RwLock::new(Arc::new(first)));
    let version = Arc::new(AtomicU64::new(0));
    let hashes = Arc::new(AtomicU64::new(0));

    for t in 0..threads {
        let cur = cur.clone();
        let version = version.clone();
        let hashes = hashes.clone();
        let log = log.clone();
        let url = url.clone();
        std::thread::spawn(move || {
            let flags = RandomXFlag::get_recommended_flags() & !RandomXFlag::FLAG_FULL_MEM;
            let mut seed: Vec<u8> = vec![];
            let mut vm: Option<RandomXVM> = None;
            let mut nonce: u32 = (t as u32).wrapping_mul(0x4000_0000 / 4).wrapping_add(12345);
            loop {
                let tpl = cur.read().unwrap().clone();
                if tpl.seed != seed || vm.is_none() {
                    let cache = RandomXCache::new(flags, &tpl.seed).expect("cache");
                    vm = Some(RandomXVM::new(flags, Some(cache), None).expect("vm"));
                    seed = tpl.seed.clone();
                }
                let my_ver = version.load(Ordering::Relaxed);
                let mut blob = tpl.hashing_blob.clone();
                while version.load(Ordering::Relaxed) == my_ver {
                    blob[39..43].copy_from_slice(&nonce.to_le_bytes());
                    let h = vm.as_ref().unwrap().calculate_hash(&blob).expect("hash");
                    hashes.fetch_add(1, Ordering::Relaxed);
                    if meets(&h, tpl.difficulty) {
                        let mut full = hex::decode(&tpl.template_blob).unwrap();
                        full[39..43].copy_from_slice(&nonce.to_le_bytes());
                        let t0 = now_ms();
                        let res = rpc(&url, "submitblock", json!([hex::encode(&full)]));
                        let t1 = now_ms();
                        let line = format!(
                            "{{\"t_ms\":{},\"t_resp_ms\":{},\"event\":\"submit\",\"thread\":{},\"tpl_height\":{},\"tpl_diff\":{},\"resp\":{}}}\n",
                            t0, t1, t, tpl.height, tpl.difficulty,
                            match &res { Ok(v) => v.to_string(), Err(e) => json!({"err": e}).to_string() }
                        );
                        log.lock().unwrap().write_all(line.as_bytes()).unwrap();
                        // Force a fresh template straight away.
                        version.fetch_add(1, Ordering::Relaxed);
                    }
                    nonce = nonce.wrapping_add(1);
                }
            }
        });
    }

    // Template refresher + hashrate log.
    let mut last_hashes = 0u64;
    let mut last_report = std::time::Instant::now();
    let mut seen_ver = 0u64;
    loop {
        std::thread::sleep(Duration::from_millis(200));
        let need = version.load(Ordering::Relaxed) != seen_ver;
        static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
        let due = {
            let mut l = LAST.lock().unwrap();
            let d = l.map(|i| i.elapsed() >= refresh).unwrap_or(true);
            if d || need { *l = Some(std::time::Instant::now()); }
            d || need
        };
        if due {
            counter += 1;
            match fetch(&url, &addr, counter) {
                Ok(t) => {
                    *cur.write().unwrap() = Arc::new(t);
                    seen_ver = version.fetch_add(1, Ordering::Relaxed) + 1;
                }
                Err(e) => eprintln!("template error: {}", e),
            }
        }
        if last_report.elapsed() >= Duration::from_secs(60) {
            let h = hashes.load(Ordering::Relaxed);
            let rate = (h - last_hashes) as f64 / last_report.elapsed().as_secs_f64();
            last_hashes = h;
            last_report = std::time::Instant::now();
            let t = cur.read().unwrap().clone();
            let line = format!("{{\"t_ms\":{},\"event\":\"rate\",\"hps\":{:.1},\"tpl_diff\":{},\"tpl_height\":{}}}\n", now_ms(), rate, t.difficulty, t.height);
            log.lock().unwrap().write_all(line.as_bytes()).unwrap();
        }
    }
}
