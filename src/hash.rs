use digest::DynDigest;
#[path = "legacy.rs"]
mod legacy;
use xxhash_rust::{xxh3::Xxh3, xxh32::Xxh32, xxh64::Xxh64};

pub struct Hash(Box<dyn Streaming + Send>);
trait Streaming {
    fn push(&mut self, data: &[u8]);
    fn finish(self: Box<Self>) -> String;
}
struct State<T, F, G>(T, F, G);
impl<T, F: Fn(&mut T, &[u8]), G: FnOnce(T) -> String> Streaming for State<T, F, G> {
    fn push(&mut self, b: &[u8]) {
        (self.1)(&mut self.0, b)
    }
    fn finish(self: Box<Self>) -> String {
        (self.2)(self.0)
    }
}
fn state<T: Send + 'static>(
    t: T,
    f: impl Fn(&mut T, &[u8]) + Send + 'static,
    g: impl FnOnce(T) -> String + Send + 'static,
) -> Hash {
    Hash(Box::new(State(t, f, g)))
}
fn crypto(t: impl DynDigest + Send + 'static) -> Hash {
    state(
        Box::new(t) as Box<dyn DynDigest + Send>,
        |h, b| h.update(b),
        |h| h.finalize().iter().map(|v| format!("{v:02x}")).collect(),
    )
}
impl Hash {
    pub fn update(&mut self, data: &[u8]) {
        self.0.push(data)
    }
    pub fn finish(self) -> String {
        self.0.finish()
    }
}

macro_rules! registry {
 ($($name:literal => $algorithm:expr),* $(,)?) => {
 pub const NAMES:&[&str]=&[$($name),*];
 pub fn hasher(name:&str,parallel:bool)->Hash {
    match name {
      "BLAKE3" if parallel => state(blake3::Hasher::new(),|h,b|{if b.len()>=1024*1024{h.update_rayon(b);}else{h.update(b);}},|h|h.finalize().to_hex().to_string()),
      $($name => $algorithm,)*
      _ => panic!("unrecognized algorithm"),
    }
 }
 }
}
macro_rules! crc {
    ($t:ty,$variant:ident,$len:literal) => {{
        static C: crc::Crc<$t> = crc::Crc::<$t>::new(&crc::$variant);
        state(
            C.digest(),
            |h, b| h.update(b),
            |h| format!(concat!("{:0", $len, "x}"), h.finalize()),
        )
    }};
}
use digest::consts::*;
registry! {
 "BLAKE3" => state(blake3::Hasher::new(),|h,b|{h.update(b);},|h|h.finalize().to_hex().to_string()),
 "XXH3-64" => state(Xxh3::new(),Xxh3::update,|h|format!("{:016x}",h.digest())),
 "XXH3-128" => state(Xxh3::new(),Xxh3::update,|h|format!("{:032x}",h.digest128())),
 "XXH64" => state(Xxh64::new(0),Xxh64::update,|h|format!("{:016x}",h.digest())),
 "XXH32" => state(Xxh32::new(0),Xxh32::update,|h|format!("{:08x}",h.digest())),
 "SHA-256"=>crypto(sha2::Sha256::default()),
 "SHA-512"=>crypto(sha2::Sha512::default()),
 "CRC-32"=>crc!(u32,CRC_32_ISO_HDLC,8),
 "CRC-32C"=>crc!(u32,CRC_32_ISCSI,8),
 "CRC-64/ECMA"=>crc!(u64,CRC_64_ECMA_182,16),
 "CRC-64/XZ"=>crc!(u64,CRC_64_XZ,16),
 "Adler-32"=>state(adler2::Adler32::new(),|h,b|h.write_slice(b),|h|format!("{:08x}",h.checksum())),
 "BLAKE2b-512"=>crypto(blake2::Blake2b512::default()),
 "BLAKE2b-384"=>crypto(blake2::Blake2b::<U48>::default()),
 "BLAKE2b-256"=>crypto(blake2::Blake2b::<U32>::default()),
 "BLAKE2b-224"=>crypto(blake2::Blake2b::<U28>::default()),
 "BLAKE2b-160"=>crypto(blake2::Blake2b::<U20>::default()),
 "BLAKE2b-128"=>crypto(blake2::Blake2b::<U16>::default()),
 "BLAKE2s-256"=>crypto(blake2::Blake2s256::default()),
 "BLAKE2s-224"=>crypto(blake2::Blake2s::<U28>::default()),
 "BLAKE2s-160"=>crypto(blake2::Blake2s::<U20>::default()),
 "BLAKE2s-128"=>crypto(blake2::Blake2s::<U16>::default()),
 "SHA-224"=>crypto(sha2::Sha224::default()),
 "SHA-384"=>crypto(sha2::Sha384::default()),
 "SHA-512/224"=>crypto(sha2::Sha512_224::default()),
 "SHA-512/256"=>crypto(sha2::Sha512_256::default()),
 "SHA3-224"=>crypto(sha3::Sha3_224::default()),
 "SHA3-256"=>crypto(sha3::Sha3_256::default()),
 "SHA3-384"=>crypto(sha3::Sha3_384::default()),
 "SHA3-512"=>crypto(sha3::Sha3_512::default()),
 "Keccak-224"=>crypto(sha3::Keccak224::default()),
 "Keccak-256"=>crypto(sha3::Keccak256::default()),
 "Keccak-384"=>crypto(sha3::Keccak384::default()),
 "Keccak-512"=>crypto(sha3::Keccak512::default()),
 "RIPEMD-128"=>crypto(ripemd::Ripemd128::default()),
 "RIPEMD-160"=>crypto(ripemd::Ripemd160::default()),
 "RIPEMD-256"=>crypto(ripemd::Ripemd256::default()),
 "RIPEMD-320"=>crypto(ripemd::Ripemd320::default()),
 "Streebog-256"=>crypto(streebog::Streebog256::default()),
 "Streebog-512"=>crypto(streebog::Streebog512::default()),
 "Whirlpool"=>crypto(whirlpool::Whirlpool::default()),
 "Tiger"=>crypto(tiger::Tiger::default()),
 "Tiger 2"=>crypto(tiger::Tiger2::default()),
 "SM3"=>crypto(sm3::Sm3::default()),
 "GOST94"=>crypto(gost94::Gost94CryptoPro::default()),
 "GOST94 Test"=>crypto(gost94::Gost94Test::default()),
 "GOST94 UA"=>crypto(gost94::Gost94UA::default()),
 "GOST94 S2015"=>crypto(gost94::Gost94s2015::default()),
 "MD5"=>crypto(md5::Md5::default()),
 "MD4"=>crypto(md4::Md4::default()),
 "MD2"=>crypto(md2::Md2::default()),
 "SHA-1"=>crypto(sha1::Sha1::default()),
 "Grindahl-256"=>legacy::legacy(0),
 "Grindahl-512"=>legacy::legacy(1),
 "Panama"=>legacy::legacy(2),
 "RadioGatun-32"=>legacy::legacy(3),
 "RadioGatun-64"=>legacy::legacy(4),
}

#[test]
fn multi_file_and_parallel_blake3_match_at_chunk_boundaries() {
    let data: Vec<u8> = (0..(4 << 20) + 37).map(|i| (i % 251) as u8).collect();
    for n in [(1 << 20) - 1, 1 << 20, (1 << 20) + 1, 4 << 20, data.len()] {
        let expected = blake3::hash(&data[..n]).to_hex().to_string();
        for parallel in [true, false] {
            let mut digest = hasher("BLAKE3", parallel);
            for chunk in data[..n].chunks(1 << 20) {
                digest.update(chunk);
            }
            assert_eq!(digest.finish(), expected);
        }
    }
}

#[test]
fn streaming_vectors() {
    assert_eq!(NAMES.len(), 57);
    for name in NAMES {
        let mut h = hasher(name, false);
        h.update(b"abc");
        let a = h.finish();
        let mut h = hasher(name, true);
        h.update(b"a");
        h.update(b"bc");
        assert_eq!(a, h.finish(), "{name}");
        match *name {
            "BLAKE3" => assert_eq!(
                a,
                "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
            ),
            "SHA-256" => assert_eq!(
                a,
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            ),
            "MD5" => assert_eq!(a, "900150983cd24fb0d6963f7d28e17f72"),
            "CRC-32" => assert_eq!(a, "352441c2"),
            _ => (),
        }
    }
}
