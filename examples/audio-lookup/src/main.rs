use manatan_audio_sdk::AudioPack;
use std::{env, error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [path, term, rest @ ..] = args.as_slice() else {
        return Err("Usage: audio-lookup PACK TERM [READING]".into());
    };
    let reading = match rest {
        [] => "",
        [reading] => reading.as_str(),
        _ => return Err("Expected at most one reading".into()),
    };
    let pack = AudioPack::open(Path::new(path))?.ok_or("Expected a Manatan audio pack")?;
    match pack.lookup(term, reading)? {
        Some(id) => {
            let clip = pack.clip(id)?.ok_or("Missing recording")?;
            println!("Clip {id}: {} bytes", clip.len());
        }
        None => println!("No matching recording"),
    }
    Ok(())
}
