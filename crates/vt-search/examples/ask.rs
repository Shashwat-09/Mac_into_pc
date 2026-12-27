//! ask <data_dir> <root> <query>: refresh the lists, then show what the search box would show.
use std::path::{Path, PathBuf};
use std::time::Instant;
use vt_search::{convert, files, Engine};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data_dir, root, query] = args.as_slice() else {
        eprintln!("usage: ask <data_dir> <root> <query>");
        std::process::exit(2);
    };
    let data_dir = Path::new(data_dir);
    let time = Instant::now();
    let engine = Engine::open(data_dir, vec![PathBuf::from(root)]);
    println!("open     {:?}", time.elapsed());
    let time = Instant::now();
    engine.refresh(true);
    println!("refresh  {:?}", time.elapsed());
    println!("apps     {}", engine.apps().len());
    println!("files    {}", files::load(data_dir).map_or(0, |f| f.len()));
    match convert::load(data_dir) {
        Some(r) => println!("rates    {} of {}", r.rates.len(), r.date),
        None => println!("rates    none"),
    }
    let time = Instant::now();
    let hits = engine.query(query, 12);
    println!("query    {:?}\n", time.elapsed());
    for h in hits {
        println!("{:>6.1} {:<8} {} | {} | {}", h.score, format!("{:?}", h.kind), h.title, h.subtitle, h.target);
    }
}
