//! The trainer menu's game actions, done by the title's own code on the title's own thread
//! (`PARADISEVI_GAME_ACTIONS=1`; `docs/mod-menu.md`, "Game actions").
//!
//! The title has a cheat system of its own, and the functions its cheats call take plain arguments: a ped and
//! a wanted level, an hour, a weather type. `paradisevi_loader::game_actions` finds them by the patterns of their
//! code and turns the title's once-a-frame call of its cheat input function into a call of [`frame_hook`]. The
//! menu (another thread) only queues a [`Request`]; the hook hands the title's deferred-call queue (the one its
//! own cheats go through) a function of ours, and that function does what was asked where the title would run
//! a cheat. Nothing of the title is called from a thread of ours.
//!
//! - `PARADISEVI_GAME_ACTIONS=1` turns it on (off by default until it has been seen to work in the title).
//! - `PARADISEVI_GAME_ACTIONS_RUN="<s>:<command>;..."` asks for commands that many seconds after the start, for a
//!   test without the keyboard: `info`, `cheat <n>`, `wanted <n>`, `time <h> [m [s]]`, `hours <+-n>`,
//!   `pause <0|1>`, `weather <n|name|free>`, `nudge <dx> <dy> <dz> [frames]`, `spawn <model name|0x key>` (a
//!   vehicle of any model the title has, made by the spawn its vehicle cheats call), `spawncheat <n>` (the vehicle
//!   of the title's cheat `n`, directly), `god <0|1>` (the player
//!   invincible, through the title's natives found by their handlers: `paradisevi_loader::natives`),
//!   `teleport <x> <y> <z>` (the title's own teleport, SET_ENTITY_COORDS, in the world's coordinates; the menu's
//!   Teleport page goes there too), `lift <metres>` (that far above the player's place in the world),
//!   and
//!   `native <0x hash> [slots]` (any native, its results into the log: the arguments are the asker's).
//! - The menu's Spawn vehicle page calls the same spawn directly, with the model key read from each of the title's
//!   nine vehicle cheats (7 to 15): a typed cheat goes through the title's bookkeeping and did not place a vehicle
//!   in the running title, while the spawn itself does (seen with `spawn sanchez` and `spawn airbus`).
//! - `PARADISEVI_GAME_ACTIONS_WARP=1` lets a teleport write the ped's position on the title's thread: an
//!   experiment, the title's own function for moving a ped was not found.
//!
//! What is done is logged to `%TEMP%\paradisevi-actions\log.txt` (addresses of the user's run: never committed).

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use paradisevi_loader::game_actions::{self as places, Site, Sites};
use paradisevi_loader::natives::{self, Natives};
use paradisevi_menu::model::Value;

use crate::player::mem;

/// The title's deferred call takes four words: what the function is given, the function, how its argument is
/// copied into the queue and how the copy is dropped (the pattern of `Site::Defer` fills them in that order).
#[repr(C)]
struct Closure {
    data: *mut u32,
    call: unsafe extern "win64" fn(*mut u32),
    copy: unsafe extern "win64" fn(*mut u32, *const u32),
    drop: unsafe extern "win64" fn(*mut u32),
}

/// What the menu (or the test script) asks the title's thread to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// One of the title's own cheats, by its number in the title's table.
    Cheat(u32),
    /// The player's wanted level; 0 clears it.
    Wanted(i32),
    /// The time of day.
    Time { hour: i32, minute: i32, second: i32 },
    /// The hour, the minute kept.
    Hour(i32),
    /// So many hours on (or back).
    Hours(i32),
    /// The clock stopped or running.
    ClockPaused(bool),
    /// The weather type with this index, kept until [`Request::WeatherFree`].
    Weather(u32),
    /// The weather forced to what it is now.
    WeatherFreeze,
    WeatherFree,
    /// The ped's position written for so many frames (`PARADISEVI_GAME_ACTIONS_WARP=1`). Relative: added to where
    /// the ped is when the request is taken.
    Warp { to: [f32; 3], relative: bool, frames: u32 },
    /// A vehicle of this model key ([`model_key`]) made by the title's vehicle spawn, as its vehicle cheats make
    /// theirs (ahead of the player; the vehicle the spawn made before goes, as with the cheats).
    Spawn(u64),
    /// The vehicle of one of the title's vehicle cheats (7 to 15), by its number: the model key is read from that
    /// cheat's own code and the spawn called with it, as the cheat does. The dispatcher is skipped, because a typed
    /// cheat goes through the title's bookkeeping and, in the running title, does not always place the vehicle.
    SpawnCheat(u32),
    /// The player given the weapon of a collection ([`_GIVE_WEAPON_COLLECTION_TO_PED`]), its weapon
    /// hash and the collection's: the give the title's own code makes when it gives a weapon to a ped.
    GiveWeapon { hash: u64, collection: u64 },
    /// The player's ped invincible or not: SET_ENTITY_INVINCIBLE on PLAYER_PED_ID's reference ([`natives`]).
    God(bool),
    /// One of the trainer's small native calls, on the player or the vehicle he is in ([`Tune`]).
    Tune(Tune),
    /// The player's ped set at a place by the title's own teleport: SET_ENTITY_COORDS on PLAYER_PED_ID's reference.
    Teleport { to: [f32; 3] },
    /// The player's ped set so many metres above (or below) its place in the world (GET_ENTITY_COORDS, then
    /// [`Request::Teleport`]).
    Lift(f32),
    /// A native by its hash with these argument slots, its first four result slots into the log (for tests: the
    /// arguments are the caller's to get right).
    Native { hash: u64, args: Vec<u64> },
    /// What the runtime sees of the title, into the log.
    Info,
}

/// The title's functions, each at the address its pattern gave.
struct Game {
    base: usize,
    size: usize,
    sites: Sites,
    cheats_update: unsafe extern "win64" fn(),
    defer: unsafe extern "win64" fn(u32, *const Closure),
    /// The title's natives by hash ([`natives::scan`]).
    natives: Natives,
}

static GAME: OnceLock<Game> = OnceLock::new();
static QUEUE: Mutex<VecDeque<Request>> = Mutex::new(VecDeque::new());
/// Times the hook ran (the title's update steps), and times our deferred work ran: inside the hook's own call,
/// and later, at the queue's point of rest.
static FRAMES: AtomicU64 = AtomicU64::new(0);
static RAN_AT_ONCE: AtomicU64 = AtomicU64::new(0);
static RAN_LATER: AtomicU64 = AtomicU64::new(0);
static IN_HOOK: AtomicBool = AtomicBool::new(false);
/// The threads the hook and the work last ran on.
static HOOK_THREAD: AtomicU64 = AtomicU64::new(0);
static WORK_THREAD: AtomicU64 = AtomicU64::new(0);
/// A panic in our work: nothing more is done in the title.
static BROKEN: AtomicBool = AtomicBool::new(false);
/// The wanted level last seen (-1: not yet), and whether the menu wants it read again.
static WANTED: AtomicI32 = AtomicI32::new(-1);
static SAMPLE: AtomicBool = AtomicBool::new(false);
static NEVER_WANTED: AtomicBool = AtomicBool::new(false);
/// God mode as last asked, and the update it was last given to the title at: kept up (a ped made anew, after a
/// death or a switch of character, is not invincible).
static GOD: AtomicBool = AtomicBool::new(false);
static GOD_AT: AtomicU64 = AtomicU64::new(0);
/// The trainer's toggles, as the menu last asked them.
static FAST_RUN: AtomicBool = AtomicBool::new(false);
static FAST_SWIM: AtomicBool = AtomicBool::new(false);
static INVISIBLE: AtomicBool = AtomicBool::new(false);
static NO_RAGDOLL: AtomicBool = AtomicBool::new(false);
static INFINITE_AMMO: AtomicBool = AtomicBool::new(false);
static NO_RELOAD: AtomicBool = AtomicBool::new(false);
/// The weapon hash and the collection the trainer's give asks the title for ([`_GIVE_WEAPON_COLLECTION_TO_PED`]):
/// the script command `give <0xhash> <0xcollection>` names them, the trainer's Give-all action gives the
/// player the weapon of the collection.
static GIVE: Mutex<(u64, u64)> = Mutex::new((0, 0));
static VEHICLE_GOD: AtomicBool = AtomicBool::new(false);
static MOON_GRAVITY: AtomicBool = AtomicBool::new(false);
static NO_TRAFFIC: AtomicBool = AtomicBool::new(false);
static NO_PEDS: AtomicBool = AtomicBool::new(false);
static NO_POLICE: AtomicBool = AtomicBool::new(false);
static SEATBELT: AtomicBool = AtomicBool::new(false);
static BOOST: AtomicBool = AtomicBool::new(false);
/// Whether a spawned vehicle is entered at once.
static SPAWN_INSIDE: AtomicBool = AtomicBool::new(false);
/// The update the persistent toggles were last given to the title at.
static TUNE_AT: AtomicU64 = AtomicU64::new(0);
/// How many of the title's updates apart the persistent toggles are given again.
const TUNE_EVERY: u64 = 60;
/// Whether the natives that give the player's place in the world were found; that place, and the update it was read
/// at (on the title's thread, every [`WORLD_EVERY`] updates: the menu's thread may not call a native).
static WORLD_ON: AtomicBool = AtomicBool::new(false);
static WORLD: Mutex<Option<[f32; 3]>> = Mutex::new(None);
static WORLD_AT: AtomicU64 = AtomicU64::new(0);
const WORLD_EVERY: u64 = 15;
static CLOCK_SYNC: AtomicBool = AtomicBool::new(false);
/// The position a warp holds, and for how many more frames.
static WARP: Mutex<Option<([f32; 3], u32)>> = Mutex::new(None);
/// The deferred call copies four bytes of this; what they are does not matter.
static TICKET: AtomicU64 = AtomicU64::new(0);

/// Jenkins one-at-a-time of the lower-cased name: the title's hash of names (its weather types').
pub fn joaat(name: &str) -> u32 {
    let mut h = 0u32;
    for c in name.to_ascii_lowercase().bytes() {
        h = h.wrapping_add(u32::from(c));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// A model's key in the title: the low 64 bits of MurmurHash3_x64_128 (seed 0) of its ASCII-lower-cased name. The
/// title's vehicle cheats hand their models' keys so (one of them is a model name's key of this hash, checked against
/// the 1.0.2.1 executable); the form is kylepelham/El1xr's finding (`modmenu/names.rs`, GPL-3.0). The hash is
/// Austin Appleby's public-domain algorithm, written here from its definition ([`murmur3_x64_128_low`]).
pub fn model_key(name: &str) -> u64 {
    murmur3_x64_128_low(&name.to_ascii_lowercase().into_bytes())
}

/// The first 64 bits (h1) of MurmurHash3_x64_128 of `data` with seed 0.
fn murmur3_x64_128_low(data: &[u8]) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    fn fmix(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
        k ^= k >> 33;
        k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^ (k >> 33)
    }
    let mix1 = |k: u64| k.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    let mix2 = |k: u64| k.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    let (mut h1, mut h2) = (0u64, 0u64);
    let blocks = data.chunks_exact(16);
    let tail = blocks.remainder();
    for block in blocks {
        let k1 = u64::from_le_bytes(block[..8].try_into().unwrap());
        let k2 = u64::from_le_bytes(block[8..].try_into().unwrap());
        h1 ^= mix1(k1);
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
        h2 ^= mix2(k2);
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let word = |bytes: &[u8]| bytes.iter().rev().fold(0u64, |v, &b| v << 8 | u64::from(b));
    if tail.len() > 8 {
        h2 ^= mix2(word(&tail[8..]));
    }
    if !tail.is_empty() {
        h1 ^= mix1(word(&tail[..tail.len().min(8)]));
    }
    h1 ^= data.len() as u64;
    h2 ^= data.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix(h1);
    h2 = fmix(h2);
    h1.wrapping_add(h2)
}

/// Natives by their hash in modpapi/scripthook-vi's native database (CC BY 4.0, build 1.0.2.1). PLAYER_PED_ID takes
/// nothing and gives the player's ped as a script reference of two slots; SET_ENTITY_INVINCIBLE takes an entity's
/// reference (two slots) and on or off.
const PLAYER_PED_ID: u64 = 0x6471_F11F_F69D_8A77;
const SET_ENTITY_INVINCIBLE: u64 = 0x3BD9_0347_5A3C_78C9;
/// SET_ENTITY_COORDS: an entity's reference (two slots), a place as four packed floats (two slots), three axis
/// flags, a flag to clear the area, and a float; the database has it go to the title's teleport. CLEAR_PLAYER_WANTED_LEVEL:
/// a ped's reference (two slots); it resets the ped's wanted state.
const SET_ENTITY_COORDS: u64 = 0xF9F5_FD94_F97B_C258;
const CLEAR_PLAYER_WANTED_LEVEL: u64 = 0x6D73_8559_B1B4_6693;
/// GET_ENTITY_COORDS: an entity's reference (two slots) and a flag; its place in the world as four floats (two
/// slots). The title keeps an entity's place at +0x70 relative to an origin of its own, which this native turns into
/// the world's coordinates SET_ENTITY_COORDS takes: a place read at +0x70 and set through the native was elsewhere
/// (run d195, the player in the bay far from the deck the numbers were read on).
const GET_ENTITY_COORDS: u64 = 0x6C66_0BB2_5792_A0F9;

/// The trainer's other natives, by the same database (build 1.0.2.1, CC BY 4.0); each is `entity/ped/vehicle
/// reference (two slots), value (one slot)` unless its name says otherwise. Confidence is the database's, kept
/// beside each: `corroborated` where the code's layout was checked, `inferred` where the name is the closest fit.
const GET_VEHICLE_PED_IS_USING: u64 = 0xE5D1_5782_9F6B_52FE; // corroborated; (ped, bool) -> vehicle
const SET_PED_MOVE_RATE_OVERRIDE: u64 = 0x5AF5_C62E_F7A4_07F0; // corroborated; (ped, float)
const SET_ENTITY_VISIBLE: u64 = 0x37B2_7ED0_E86B_4B03; // corroborated; (entity, bool)
const SET_PED_CAN_RAGDOLL: u64 = 0xA95A_B1D5_4ED7_C88F; // corroborated; (ped, bool)
const SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT: u64 = 0x16F5_45DA_2066_C11A; // corroborated; (ped, bool)
const SET_PED_INFINITE_AMMO_CLIP: u64 = 0x4943_58BE_0455_E1F9; // corroborated; (ped, bool)
const SET_VEHICLE_FIXED: u64 = 0x562E_51A9_867E_ED7D; // corroborated; (vehicle)
const SET_VEHICLE_ENGINE_HEALTH: u64 = 0x74B9_AB10_7423_A466; // corroborated; (vehicle, float)
const SET_VEHICLE_BODY_HEALTH: u64 = 0x0D73_985F_AA33_551B; // corroborated; (vehicle, float)
const SET_VEHICLE_DIRT_LEVEL: u64 = 0x116E_A2F5_8A73_CB9F; // corroborated; (vehicle, float)
const PLACE_ENTITY_ON_GROUND_PROPERLY: u64 = 0x6188_D2D6_6A78_6EC4; // corroborated; (entity, bool)
const SET_GRAVITY_LEVEL: u64 = 0x469B_4D71_49A5_CD26; // inferred: one int stored in a global
const SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x03D8_4ECC_9F9C_8B14; // corroborated; (float)
const SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x6F1E_15F3_E06E_2BBB; // corroborated; (float)
const SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0xC729_E2B5_0120_5689; // corroborated; (float)
const SET_PED_DENSITY_MULTIPLIER_THIS_FRAME: u64 = 0x20E1_0293_D13A_DD21; // inferred; (float)
const SET_POLICE_IGNORE_PLAYER: u64 = 0x3CDC_5451_252F_7504; // inferred: flag 6 of the ped's script flags
const SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE: u64 = 0xE4B8_83B7_859A_CA96; // corroborated; (ped, int state: 1 none)
const MODIFY_VEHICLE_TOP_SPEED: u64 = 0x8B35_3295_CA52_6C73; // corroborated; (vehicle, float)
const GET_PLAYERS_LAST_VEHICLE: u64 = 0xF4F4_E615_D069_188D; // verified-medium; () -> vehicle
const SET_PED_INTO_VEHICLE: u64 = 0x61E3_F9C2_08A4_F29D; // corroborated; (ped, vehicle, int seat)
/// `_GIVE_WEAPON_COLLECTION_TO_PED`: the title's give of a weapon (and its ammo) to a ped, by the
/// database's name and hash; guide confidence, confirmed in game (the call sites in gameplay code,
/// and in game: applying a collection changed what `HAS_PED_GOT_WEAPON` reported).
const _GIVE_WEAPON_COLLECTION_TO_PED: u64 = 0x338D_A2FB_7665_FB50;
/// What [`Request::Tune`] asks of the title. The toggles are kept up on the title's thread: the title makes a
/// ped anew after a death or a character switch, and some of its settings are per frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tune {
    FastRun(bool),
    FastSwim(bool),
    Invisible(bool),
    NoRagdoll(bool),
    InfiniteAmmo(bool),
    NoReload(bool),
    VehicleGod(bool),
    Repair,
    Clean,
    Flip,
    MoonGravity(bool),
    NoTraffic(bool),
    NoPeds(bool),
    NoPolice(bool),
    Seatbelt(bool),
    Boost(bool),
}

/// The most argument slots a native call passes.
const NATIVE_SLOTS: usize = 32;

/// A native's call context as its handler reads it ([`natives`]): the argument slots, where the results go, and the
/// argument count (a negative one sends the handler down its error block); room after it for fields some handlers
/// may use. After kylepelham/El1xr's `modmenu/natives.rs` (GPL-3.0).
#[repr(C)]
struct CallContext {
    args: *mut u64,
    ret: *mut u64,
    count: i32,
    rest: [u32; 23],
}

/// Argument or result slots, 16-byte aligned: a vector is four packed floats in two slots, which a handler may move
/// with aligned loads and stores.
#[repr(C, align(16))]
struct Slots([u64; NATIVE_SLOTS]);

/// Calls the native handler at `entry` with `args` (at most [`NATIVE_SLOTS`]); its first four result slots.
///
/// # Safety
/// `entry` is a native handler of the title ([`natives::scan`]), called on a title thread with the arguments that
/// native takes.
unsafe fn call_native(entry: usize, args: &[u64]) -> [u64; 4] {
    let mut slots = Slots([0; NATIVE_SLOTS]);
    let n = args.len().min(NATIVE_SLOTS);
    slots.0[..n].copy_from_slice(&args[..n]);
    let mut ret = Slots([0; NATIVE_SLOTS]);
    let mut context = CallContext { args: slots.0.as_mut_ptr(), ret: ret.0.as_mut_ptr(), count: n as i32, rest: [0; 23] };
    // SAFETY: the caller's contract: a handler, which takes one call context.
    let handler: unsafe extern "win64" fn(*mut CallContext) = unsafe { std::mem::transmute(entry) };
    // SAFETY: as above; the context and its slots live through the call.
    unsafe { handler(&mut context) };
    [ret.0[0], ret.0[1], ret.0[2], ret.0[3]]
}

/// A vehicle cheat handler's model key: the first `mov rcx, imm64; call rel32` in its code. Cheats 7 and 10 check
/// the player's state first, so their `mov rcx` is a few dozen bytes in rather than at the start.
fn cheat_key(code: &[u8]) -> Option<u64> {
    for i in 0..code.len().checked_sub(10)? {
        if code[i] == 0x48 && code[i + 1] == 0xB9 && code[i + 10] == 0xE8 {
            return Some(u64::from_le_bytes(code[i + 2..i + 10].try_into().unwrap()));
        }
    }
    None
}

/// Where a vehicle cheat's handler at `at` calls, if it is one: `sub rsp, 28h; mov rcx, imm64` (the model's key),
/// then `call rel32` (`code` from `at` on, 19 bytes or more).
fn spawn_call_target(code: &[u8], at: usize) -> Option<usize> {
    let code = code.get(..19)?;
    if code[..6] != [0x48, 0x83, 0xEC, 0x28, 0x48, 0xB9] || code[14] != 0xE8 {
        return None;
    }
    let rel = i32::from_le_bytes(code[15..19].try_into().ok()?);
    (at + 19).checked_add_signed(rel as isize)
}

/// The names the menu's weather choices are looked up by in the title's table of weather types (which holds
/// the hashes of its types' names, loaded from the title's data), in the order of the menu's list.
pub const WEATHER_NAMES: [&str; 9] = [
    "EXTRASUNNY",
    "CLEAR",
    "CLOUDS",
    "OVERCAST",
    "FOGGY",
    "RAIN",
    "THUNDER",
    "SMOG",
    "WINDY",
];

/// The menu's vehicle items, in the order of the title's nine vehicle cheats (7 to 15). Which vehicle each
/// cheat holds is not known: the labels are the menu's, the order is the table's.
const SPAWNS: [&str; 9] = [
    "spawn.sports",
    "spawn.super",
    "spawn.muscle",
    "spawn.suv",
    "spawn.offroad",
    "spawn.bike",
    "spawn.boat",
    "spawn.heli",
    "spawn.plane",
];
/// The title's cheat for health and armour, and the first of its vehicle cheats.
const CHEAT_HEALTH: u32 = 2;
const CHEAT_VEHICLES: u32 = 7;

/// Where an index is in a list of hashes.
fn index_of(hashes: &[u32], hash: u32) -> Option<usize> {
    hashes.iter().position(|h| *h == hash)
}

/// One command of `PARADISEVI_GAME_ACTIONS_RUN`. A weather name is given back as text: only the running title has
/// the table it is looked up in.
#[derive(Debug, PartialEq)]
enum Command {
    Do(Request),
    WeatherNamed(String),
}

fn parse_command(text: &str) -> Result<Command, String> {
    let mut words = text.split_whitespace();
    let name = words.next().ok_or("an empty command")?;
    let rest: Vec<&str> = words.collect();
    let int = |i: usize| -> Result<i32, String> {
        let word = rest.get(i).ok_or_else(|| format!("{name}: a number is missing"))?;
        word.parse::<i32>().map_err(|_| format!("{name}: {word} is not a number"))
    };
    let float = |i: usize| -> Result<f32, String> {
        let word = rest.get(i).ok_or_else(|| format!("{name}: a number is missing"))?;
        word.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{name}: {word} is not a number"))
    };
    Ok(Command::Do(match name {
        "info" => Request::Info,
        "cheat" => Request::Cheat(u32::try_from(int(0)?).map_err(|_| "cheat: a number from 0 on")?),
        "wanted" => Request::Wanted(int(0)?),
        "time" => Request::Time {
            hour: int(0)?,
            minute: if rest.len() > 1 { int(1)? } else { 0 },
            second: if rest.len() > 2 { int(2)? } else { 0 },
        },
        "hours" => Request::Hours(int(0)?),
        "pause" => Request::ClockPaused(int(0)? != 0),
        "weather" => match rest.first().copied() {
            Some("free") => Request::WeatherFree,
            Some("freeze") => Request::WeatherFreeze,
            Some(word) => match word.parse::<u32>() {
                Ok(index) => Request::Weather(index),
                Err(_) => return Ok(Command::WeatherNamed(word.to_owned())),
            },
            None => return Err("weather: a type's number or name, or free".into()),
        },
        "nudge" => Request::Warp {
            to: [float(0)?, float(1)?, float(2)?],
            relative: true,
            frames: if rest.len() > 3 { int(3)?.clamp(1, 600) as u32 } else { 30 },
        },
        "spawn" => {
            let word = rest.first().ok_or("spawn: a model's name or 0x key")?;
            Request::Spawn(match word.strip_prefix("0x") {
                Some(hex) => u64::from_str_radix(hex, 16).map_err(|_| format!("spawn: {word} is not a key"))?,
                None => model_key(word),
            })
        }
        "spawncheat" => Request::SpawnCheat(u32::try_from(int(0)?).map_err(|_| "spawncheat: a cheat number from 0 on")?),
        "give" => {
            let hex = |i: usize| -> Result<u64, String> {
                let word = rest.get(i).ok_or("give: a weapon hash and its collection")?;
                u64::from_str_radix(word.strip_prefix("0x").unwrap_or(word), 16).map_err(|_| format!("give: {word} is not a 0x hash"))
            };
            let hash = hex(0)?;
            let collection = hex(1)?;
            *GIVE.lock().unwrap_or_else(|e| e.into_inner()) = (hash, collection);
            Request::GiveWeapon { hash, collection }
        }
        "god" => Request::God(int(0)? != 0),
        "fastrun" => Request::Tune(Tune::FastRun(int(0)? != 0)),
        "invisible" => Request::Tune(Tune::Invisible(int(0)? != 0)),
        "ragdoll" => Request::Tune(Tune::NoRagdoll(int(0)? != 0)),
        "infammo" => Request::Tune(Tune::InfiniteAmmo(int(0)? != 0)),
        "vehgod" => Request::Tune(Tune::VehicleGod(int(0)? != 0)),
        "repair" => {
            if !rest.is_empty() {
                return Err("repair: it takes no argument".into());
            }
            Request::Tune(Tune::Repair)
        }
        "clean" => {
            if !rest.is_empty() {
                return Err("clean: it takes no argument".into());
            }
            Request::Tune(Tune::Clean)
        }
        "flip" => {
            if !rest.is_empty() {
                return Err("flip: it takes no argument".into());
            }
            Request::Tune(Tune::Flip)
        }
        "moongravity" => Request::Tune(Tune::MoonGravity(int(0)? != 0)),
        "notraffic" => Request::Tune(Tune::NoTraffic(int(0)? != 0)),
        "nopeds" => Request::Tune(Tune::NoPeds(int(0)? != 0)),
        "nopolice" => Request::Tune(Tune::NoPolice(int(0)? != 0)),
        "seatbelt" => Request::Tune(Tune::Seatbelt(int(0)? != 0)),
        "boost" => Request::Tune(Tune::Boost(int(0)? != 0)),
        "teleport" => Request::Teleport { to: [float(0)?, float(1)?, float(2)?] },
        "lift" => Request::Lift(float(0)?),
        "native" => {
            let slot = |word: &str| -> Result<u64, String> {
                match word.strip_prefix("0x") {
                    Some(hex) => u64::from_str_radix(hex, 16).ok(),
                    None => word.parse::<i64>().ok().map(|v| v as u64),
                }
                .ok_or_else(|| format!("native: {word} is not a number"))
            };
            let hash = rest.first().ok_or("native: a hash (0x...) and its arguments")?;
            if !hash.starts_with("0x") {
                return Err(format!("native: {hash} is not a 0x hash"));
            }
            let args = rest[1..].iter().map(|w| slot(w)).collect::<Result<Vec<u64>, String>>()?;
            if args.len() > NATIVE_SLOTS {
                return Err(format!("native: at most {NATIVE_SLOTS} arguments"));
            }
            Request::Native { hash: slot(hash)?, args }
        }
        _ => return Err(format!("{name}: not a command")),
    }))
}

/// `PARADISEVI_GAME_ACTIONS_RUN`: `<seconds>:<command>` parts between `;`, in the order given.
fn parse_script(text: &str) -> Result<Vec<(f32, Command)>, String> {
    text.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (at, command) = part.split_once(':').ok_or_else(|| format!("{part}: expected <seconds>:<command>"))?;
            let at = at.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s >= 0.0);
            Ok((at.ok_or_else(|| format!("{part}: the seconds do not read"))?, parse_command(command)?))
        })
        .collect()
}

fn valid_time(hour: i32, minute: i32, second: i32) -> bool {
    (0..24).contains(&hour) && (0..60).contains(&minute) && (0..60).contains(&second)
}

fn out_dir() -> PathBuf {
    std::env::temp_dir().join("paradisevi-actions")
}

/// A line for the console and the log file.
fn log(line: &str) {
    use std::io::Write as _;
    eprintln!("ParadiseVI: game actions: {line}");
    let dir = out_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("log.txt")) {
        let _ = writeln!(file, "{line}");
    }
}

fn thread_id() -> u64 {
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    // SAFETY: a call without arguments or conditions.
    u64::from(unsafe { GetCurrentThreadId() })
}

/// The PC's local hour, minute and second.
fn local_time() -> (i32, i32, i32) {
    unsafe extern "system" {
        fn GetLocalTime(time: *mut [u16; 8]);
    }
    let mut time = [0u16; 8];
    // SAFETY: fills the eight words of a SYSTEMTIME.
    unsafe { GetLocalTime(&mut time) };
    (i32::from(time[4]), i32::from(time[5]), i32::from(time[6]))
}

fn read_u32(address: usize) -> Option<u32> {
    let mut b = [0u8; 4];
    mem::read(address, &mut b).then(|| u32::from_le_bytes(b))
}

/// Three floats at `address`, when they are numbers of a place in a world.
fn read_vector(address: usize) -> Option<[f32; 3]> {
    let b = mem::read_vec(address, 12)?;
    let v: [f32; 3] = std::array::from_fn(|i| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()));
    v.iter().all(|c| c.is_finite() && c.abs() < 1.0e6).then_some(v)
}

/// What the weather state holds.
struct Weather {
    hashes: Vec<u32>,
    prev: u32,
    next: u32,
    forced: u32,
}

const CHEAT_SITES: &[Site] = &[Site::CheatDispatch, Site::CheatTable, Site::PlayerPed];
const WANTED_SITES: &[Site] = &[Site::WantedSet, Site::WantedGet, Site::WantedLevelAt, Site::PlayerPed];
const CLOCK_SITES: &[Site] = &[Site::ClockSet, Site::ClockTime];
const PAUSE_SITES: &[Site] = &[Site::ClockPaused];
const WEATHER_SITES: &[Site] = &[
    Site::WeatherForce,
    Site::WeatherClear,
    Site::Weather,
    Site::WeatherPrev,
    Site::WeatherNext,
    Site::WeatherForced,
    Site::WeatherTypes,
];

impl Game {
    /// The site's address in this run.
    fn at(&self, site: Site) -> Option<usize> {
        self.sites.get(site).map(|rva| self.base + rva)
    }

    /// The player's ped, when there is one.
    fn ped(&self) -> Option<usize> {
        let ped = mem::read_u64(self.at(Site::PlayerPed)?)? as usize;
        (ped > 0x10000).then_some(ped)
    }

    fn position(&self) -> Option<[f32; 3]> {
        read_vector(self.ped()? + places::ENTITY_POSITION_AT)
    }

    fn forward(&self) -> Option<[f32; 3]> {
        read_vector(self.ped()? + places::ENTITY_FORWARD_AT)
    }

    /// Hour, minute, second.
    fn clock(&self) -> Option<(i32, i32, i32)> {
        let b = mem::read_vec(self.at(Site::ClockTime)?, 12)?;
        let n = |i: usize| i32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        valid_time(n(0), n(1), n(2)).then(|| (n(0), n(1), n(2)))
    }

    fn weather(&self) -> Option<Weather> {
        let count = read_u32(self.at(Site::Weather)?)? as usize;
        let types = mem::read_u64(self.at(Site::WeatherTypes)?)? as usize;
        // A table that is not loaded yet, or is not one.
        if count == 0 || count > 256 || types < 0x10000 {
            return None;
        }
        let hashes = (0..count)
            .map(|i| read_u32(types + i * places::WEATHER_TYPE_STRIDE))
            .collect::<Option<Vec<u32>>>()?;
        Some(Weather {
            hashes,
            prev: read_u32(self.at(Site::WeatherPrev)?)?,
            next: read_u32(self.at(Site::WeatherNext)?)?,
            forced: read_u32(self.at(Site::WeatherForced)?)?,
        })
    }

    /// Whether what `sites` name was found and the title's update runs.
    fn ready(&self, sites: &[Site], needs_player: bool) -> Result<(), String> {
        if BROKEN.load(Ordering::Relaxed) {
            return Err("Stopped: the runtime's own work in the title failed once (see the log).".into());
        }
        if !self.sites.has(sites) {
            return Err("Not in this executable: the title's code for it was not found (another build).".into());
        }
        if FRAMES.load(Ordering::Relaxed) == 0 {
            return Err("Not yet: the title's update has not run (still loading).".into());
        }
        if needs_player && self.ped().is_none() {
            return Err("Not yet: there is no player in the world.".into());
        }
        Ok(())
    }

    /// The wanted level of the ped at `ped`.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn wanted_level(&self, ped: usize) -> Option<i32> {
        let get: unsafe extern "win64" fn(u32) -> usize =
            // SAFETY: the address of the title's function, found by its pattern.
            unsafe { std::mem::transmute(self.at(Site::WantedGet)?) };
        let id = read_u32(ped + places::ENTITY_ID_AT)?;
        // SAFETY: the title's own lookup, called as the title's wanted-level function calls it.
        let state = unsafe { get(id) };
        if state < 0x10000 {
            return None;
        }
        read_u32(state + self.sites.get(Site::WantedLevelAt)?).map(|level| level as i32)
    }

    /// Does one request.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn perform(&self, request: &Request, frame: u64) -> Result<String, String> {
        let missing = "the title's code for it was not found";
        match *request {
            Request::Cheat(number) => {
                if number >= places::CHEATS {
                    return Err(format!("cheat {number}: the title's table has {} cheats", places::CHEATS));
                }
                let (Some(dispatch), Some(table)) = (self.at(Site::CheatDispatch), self.at(Site::CheatTable)) else {
                    return Err(missing.into());
                };
                // The table's entry is a function of the title, or the table is not what it was taken for.
                let handler = mem::read_u64(table + number as usize * 8).unwrap_or(0) as usize;
                if !(self.base..self.base + self.size).contains(&handler) {
                    return Err(format!("cheat {number}: the table's entry is not code of the title"));
                }
                let dispatch: unsafe extern "win64" fn(*const u32) =
                    // SAFETY: the address of the title's dispatcher, found by its pattern.
                    unsafe { std::mem::transmute(dispatch) };
                // SAFETY: what the title does with a typed cheat: the dispatcher with the cheat's number.
                unsafe { dispatch(&number) };
                Ok(format!("cheat {number} run by the title"))
            }
            Request::Wanted(level) => {
                let level = level.clamp(0, 6);
                let ped = self.ped().ok_or("no player")?;
                let Some(set) = self.at(Site::WantedSet) else { return Err(missing.into()) };
                // SAFETY: forwarded from this function's contract.
                let now = unsafe { self.wanted_level(ped) }.ok_or("the player has no wanted state")?;
                if now == level {
                    return Ok(format!("wanted level already {level}"));
                }
                let set: unsafe extern "win64" fn(usize, i32, u32, u32, u32) =
                    // SAFETY: the address of the title's function, found by its pattern.
                    unsafe { std::mem::transmute(set) };
                // The flags the title's own two cheats pass: (0, 1, 1) to raise, (1, 1, 1) to lower.
                // SAFETY: the title's function with the player's ped, as its cheats call it.
                unsafe { set(ped, level, u32::from(level < now), 1, 1) };
                // Cleared, the HUD kept its stars (run d179): the native that resets the ped's wanted state too.
                if level == 0 && self.natives.find(CLEAR_PLAYER_WANTED_LEVEL).is_some() {
                    // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments, and
                    // CLEAR_PLAYER_WANTED_LEVEL the reference's two slots.
                    if let Ok(me) = unsafe { self.native(PLAYER_PED_ID, &[]) }
                        && me[0] != 0
                    {
                        let _ = unsafe { self.native(CLEAR_PLAYER_WANTED_LEVEL, &[me[0], me[1]]) };
                    }
                }
                // SAFETY: forwarded from this function's contract.
                let after = unsafe { self.wanted_level(ped) }.unwrap_or(-1);
                WANTED.store(after, Ordering::Relaxed);
                Ok(format!("wanted level {now} -> {level} asked, now {after}"))
            }
            Request::Time { hour, minute, second } => {
                if !valid_time(hour, minute, second) {
                    return Err(format!("{hour}:{minute}:{second} is not a time of day"));
                }
                let Some(set) = self.at(Site::ClockSet) else { return Err(missing.into()) };
                let before = self.clock();
                let set: unsafe extern "win64" fn(i32, i32, i32) =
                    // SAFETY: the address of the title's function, found by its pattern.
                    unsafe { std::mem::transmute(set) };
                // SAFETY: the title's own setter of the time of day, three numbers in range.
                unsafe { set(hour, minute, second) };
                Ok(format!("time {before:?} -> {:?}", self.clock()))
            }
            Request::Hour(hour) => {
                let (_, minute, _) = self.clock().ok_or("the clock does not read")?;
                // SAFETY: forwarded from this function's contract.
                unsafe { self.perform(&Request::Time { hour, minute, second: 0 }, frame) }
            }
            Request::Hours(by) => {
                let (hour, minute, second) = self.clock().ok_or("the clock does not read")?;
                let hour = (hour + by).rem_euclid(24);
                // SAFETY: forwarded from this function's contract.
                unsafe { self.perform(&Request::Time { hour, minute, second }, frame) }
            }
            Request::ClockPaused(paused) => {
                let at = self.at(Site::ClockPaused).ok_or(missing)?;
                // The title's own setter is this one store.
                if !mem::write(at, &[u8::from(paused)]) {
                    return Err("the clock's switch could not be written".into());
                }
                Ok(format!("clock {}", if paused { "stopped" } else { "running" }))
            }
            Request::Weather(index) => {
                let weather = self.weather().ok_or("the weather table does not read")?;
                if index as usize >= weather.hashes.len() {
                    return Err(format!("weather {index}: the title has {} types", weather.hashes.len()));
                }
                let Some(force) = self.at(Site::WeatherForce) else { return Err(missing.into()) };
                let force: unsafe extern "win64" fn(u32, u32) =
                    // SAFETY: the address of the title's function, found by its pattern.
                    unsafe { std::mem::transmute(force) };
                // SAFETY: the title's own function, with a type index below its count and no flag.
                unsafe { force(index, 0) };
                let after = self.weather().map(|w| (w.prev, w.next, w.forced as i32));
                Ok(format!("weather type {index} forced (was {} -> {}), now {after:?}", weather.prev, weather.next))
            }
            Request::WeatherFreeze => {
                let weather = self.weather().ok_or("the weather table does not read")?;
                // SAFETY: forwarded from this function's contract.
                unsafe { self.perform(&Request::Weather(weather.next), frame) }
            }
            Request::WeatherFree => {
                let Some(clear) = self.at(Site::WeatherClear) else { return Err(missing.into()) };
                let clear: unsafe extern "win64" fn() =
                    // SAFETY: the address of the title's function, found by its pattern.
                    unsafe { std::mem::transmute(clear) };
                // SAFETY: the title's own function, which takes nothing.
                unsafe { clear() };
                Ok("weather runs again".into())
            }
            Request::Warp { to, relative, frames } => {
                if !warp_allowed() {
                    return Err("moving the ped is an experiment: PARADISEVI_GAME_ACTIONS_WARP=1 allows it".into());
                }
                let here = self.position().ok_or("no player")?;
                let to = if relative { [here[0] + to[0], here[1] + to[1], here[2] + to[2]] } else { to };
                *WARP.lock().unwrap_or_else(|e| e.into_inner()) = Some((to, frames.max(1)));
                Ok(format!("ped at {here:?}: its position is written as {to:?} for {frames} frames"))
            }
            Request::Spawn(key) => self.spawn_at(key, "by its model's key"),
            Request::SpawnCheat(number) => {
                let key = self.cheat_model(number)?;
                self.spawn_at(key, &format!("cheat {number}'s vehicle"))
            }
            Request::GiveWeapon { hash, collection } => {
                // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                // SAFETY: as above; the give takes the player's reference and its weapon hash and the
                // collection's.
                let out = unsafe { self.native(_GIVE_WEAPON_COLLECTION_TO_PED, &[me[0], me[1], hash, collection]) }?;
                Ok(format!("gave the player weapon {hash:#x} of collection {collection:#x}: {out:x?}"))
            }
            Request::God(on) => {
                GOD.store(on, Ordering::Relaxed);
                GOD_AT.store(frame, Ordering::Relaxed);
                // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                // SAFETY: as above; SET_ENTITY_INVINCIBLE with the reference's two slots and on or off.
                unsafe { self.native(SET_ENTITY_INVINCIBLE, &[me[0], me[1], u64::from(on)]) }?;
                Ok(format!("god mode {} (the player's reference {:#x} {:#x})", if on { "on" } else { "off" }, me[0], me[1]))
            }
            Request::Tune(tune) => {
                // SAFETY: forwarded from this function's contract.
                unsafe { self.tune(tune) }
            }
            Request::Teleport { to } => {
                // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
                let me = unsafe { self.native(PLAYER_PED_ID, &[]) }?;
                if me[0] == 0 {
                    return Err("no player reference".into());
                }
                let [x, y, z] = to.map(f32::to_bits);
                let place = [u64::from(x) | u64::from(y) << 32, u64::from(z)];
                // The three axis flags off and the area cleared, as the studio's earlier games' trainers call it
                // (what the flags do here is not checked); the last float 0.
                // SAFETY: as above; SET_ENTITY_COORDS with its nine slots.
                unsafe { self.native(SET_ENTITY_COORDS, &[me[0], me[1], place[0], place[1], 0, 0, 0, 1, 0]) }?;
                // SAFETY: forwarded from this function's contract.
                let world = unsafe { self.world_position() };
                Ok(format!(
                    "the player set at ({:.1}, {:.1}, {:.1}); now at {world:?} in the world ({:?} as the ped keeps it)",
                    to[0],
                    to[1],
                    to[2],
                    self.position()
                ))
            }
            Request::Lift(by) => {
                // SAFETY: forwarded from this function's contract.
                let [x, y, z] = unsafe { self.world_position() }.ok_or("the player's place in the world does not read")?;
                // SAFETY: as above.
                unsafe { self.perform(&Request::Teleport { to: [x, y, z + by] }, frame) }
            }
            Request::Native { hash, ref args } => {
                // SAFETY: forwarded from this function's contract; the arguments are the asker's.
                let out = unsafe { self.native(hash, args) }?;
                Ok(format!("native {hash:#018x} {args:x?}: {out:x?}"))
            }
            // SAFETY: forwarded from this function's contract.
            Request::Info => Ok(unsafe { self.info(frame) }),
        }
    }

    /// The player's place in the world ([`GET_ENTITY_COORDS`] on PLAYER_PED_ID's reference).
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn world_position(&self) -> Option<[f32; 3]> {
        // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
        let me = unsafe { self.native(PLAYER_PED_ID, &[]) }.ok()?;
        if me[0] == 0 {
            return None;
        }
        // SAFETY: as above; GET_ENTITY_COORDS with the reference's two slots and its flag.
        let out = unsafe { self.native(GET_ENTITY_COORDS, &[me[0], me[1], 1]) }.ok()?;
        let place = [out[0] as u32, (out[0] >> 32) as u32, out[1] as u32].map(f32::from_bits);
        place.iter().all(|c| c.is_finite() && c.abs() < 1.0e6).then_some(place)
    }

    /// Calls the native with `hash` ([`call_native`]); its first four result slots.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call, with the arguments that native takes.
    unsafe fn native(&self, hash: u64, args: &[u64]) -> Result<[u64; 4], String> {
        let rva = self.natives.find(hash).ok_or_else(|| format!("native {hash:#018x}: not found in this executable"))?;
        if args.len() > NATIVE_SLOTS {
            return Err(format!("native {hash:#018x}: at most {NATIVE_SLOTS} arguments"));
        }
        // SAFETY: a handler the scan found in the image; the rest is the caller's contract.
        Ok(unsafe { call_native(self.base + rva as usize, args) })
    }

    /// The title's vehicle spawn: the function its vehicle cheats call with their model's key, read from their
    /// code through the cheat table ([`spawn_call_target`]). Every handler of that form must call the same function,
    /// inside the image, and there must be two or more of them, or the table is not what it was taken for.
    fn spawn_function(&self) -> Result<usize, String> {
        let table = self.at(Site::CheatTable).ok_or("the title's cheat table was not found")?;
        let mut target = None;
        let mut seen = 0;
        for slot in 0..places::CHEATS as usize {
            let Some(handler) = mem::read_u64(table + slot * 8).map(|v| v as usize) else { continue };
            if !(self.base..self.base + self.size).contains(&handler) {
                continue;
            }
            let Some(code) = mem::read_vec(handler, 19) else { continue };
            let Some(to) = spawn_call_target(&code, handler) else { continue };
            if target.is_some_and(|t| t != to) {
                return Err("the vehicle cheats call different functions".into());
            }
            target = Some(to);
            seen += 1;
        }
        match target {
            Some(to) if seen >= 2 && (self.base..self.base + self.size).contains(&to) => Ok(to),
            _ => Err(format!("the title's vehicle spawn was not found ({seen} cheats of its form)")),
        }
    }

    /// A vehicle cheat's model key, read from the handler its table entry names ([`cheat_key`]).
    fn cheat_model(&self, number: u32) -> Result<u64, String> {
        if number >= places::CHEATS {
            return Err(format!("cheat {number}: the title's table has {} cheats", places::CHEATS));
        }
        let table = self.at(Site::CheatTable).ok_or("the title's cheat table was not found")?;
        let handler = mem::read_u64(table + number as usize * 8).unwrap_or(0) as usize;
        if !(self.base..self.base + self.size).contains(&handler) {
            return Err(format!("cheat {number}: the table's entry is not code of the title"));
        }
        // 64 bytes: the cheats that take the player out of a vehicle first put their `mov rcx` past the check.
        let code = mem::read_vec(handler, 64).ok_or_else(|| format!("cheat {number}: its code does not read"))?;
        cheat_key(&code).ok_or_else(|| format!("cheat {number}: it is not a vehicle cheat"))
    }

    /// Calls the title's vehicle spawn with `key` (`how` says where the key came from).
    fn spawn_at(&self, key: u64, how: &str) -> Result<String, String> {
        self.ped().ok_or("no player")?;
        let spawn = self.spawn_function()?;
        let call: unsafe extern "win64" fn(u64) =
            // SAFETY: the function the title's vehicle cheats call, taken from their code.
            unsafe { std::mem::transmute(spawn) };
        // SAFETY: what the title's vehicle cheats do on this thread: the spawn with a model's key.
        unsafe { call(key) };
        let mut line = format!("vehicle {key:#018x} ({how}) asked of the title's spawn (+{:#x})", spawn - self.base);
        if SPAWN_INSIDE.load(Ordering::Relaxed) {
            // SAFETY: forwarded from this function's thread; the spawn has just made the vehicle.
            match unsafe { self.enter_last_vehicle() } {
                Ok(()) => line.push_str("; the player is put in it"),
                Err(why) => line.push_str(&format!("; the player is not put in it: {why}")),
            }
        }
        Ok(line)
    }

    /// Puts the player in the vehicle the title last made him, through the natives that give it and the seat.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn enter_last_vehicle(&self) -> Result<(), String> {
        // SAFETY: forwarded from this function's contract; GET_PLAYERS_LAST_VEHICLE takes no arguments.
        let vehicle = unsafe { self.native(GET_PLAYERS_LAST_VEHICLE, &[])? };
        if vehicle[0] == 0 {
            return Err("the title has no last vehicle yet".into());
        }
        let [ped, high] = unsafe { self.ped_ref()? };
        // SAFETY: as above; SET_PED_INTO_VEHICLE takes the ped, the vehicle's reference, and a seat (-1: the
        // driver's).
        unsafe { self.native(SET_PED_INTO_VEHICLE, &[ped, high, vehicle[0], vehicle[1], u64::MAX]) }?;
        Ok(())
    }

    /// The player's reference, two slots, as PLAYER_PED_ID gives it.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn ped_ref(&self) -> Result<[u64; 2], String> {
        // SAFETY: forwarded from this function's contract; PLAYER_PED_ID takes no arguments.
        let me = unsafe { self.native(PLAYER_PED_ID, &[])? };
        (me[0] != 0).then_some([me[0], me[1]]).ok_or_else(|| "no player reference".to_owned())
    }

    /// The vehicle the player is in, through the native that gives it: an error on foot.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn vehicle_ref(&self) -> Result<[u64; 2], String> {
        if self.at(Site::PlayerVehicle).and_then(mem::read_u64).is_none_or(|v| v == 0) {
            return Err("not in a vehicle".into());
        }
        // SAFETY: forwarded from this function's contract.
        let [ped, high] = unsafe { self.ped_ref()? };
        // SAFETY: as above; GET_VEHICLE_PED_IS_USING takes the ped's reference and a flag (0: the vehicle it is
        // in, not the one it left).
        let vehicle = unsafe { self.native(GET_VEHICLE_PED_IS_USING, &[ped, high, 0])? };
        (vehicle[0] != 0).then_some([vehicle[0], vehicle[1]]).ok_or_else(|| "not in a vehicle".to_owned())
    }

    /// One of the trainer's small calls ([`Tune`]), on the player or the vehicle he is in.
    ///
    /// # Safety
    /// On the title's thread.
    unsafe fn tune(&self, tune: Tune) -> Result<String, String> {
        let rate = |on: bool| u64::from(if on { 1.6f32 } else { 1.0f32 }.to_bits());
        let density = |on: bool| u64::from(if on { 0.0f32 } else { 1.0f32 }.to_bits());
        match tune {
            Tune::FastRun(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                let active = on || FAST_SWIM.load(Ordering::Relaxed);
                // SAFETY: as ped_ref; SET_PED_MOVE_RATE_OVERRIDE takes the ped and its rate (resets each frame).
                unsafe { self.native(SET_PED_MOVE_RATE_OVERRIDE, &[ped, high, rate(active)]) }?;
                Ok(format!("fast run {}", if on { "on" } else { "off" }))
            }
            Tune::FastSwim(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                let active = on || FAST_RUN.load(Ordering::Relaxed);
                // SAFETY: as ped_ref; SET_PED_MOVE_RATE_OVERRIDE scales both run and swim speed.
                unsafe { self.native(SET_PED_MOVE_RATE_OVERRIDE, &[ped, high, rate(active)]) }?;
                Ok(format!("fast swim {}", if on { "on" } else { "off" }))
            }
            Tune::Invisible(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                // SAFETY: as above; SET_ENTITY_VISIBLE takes the entity and whether it is seen.
                unsafe { self.native(SET_ENTITY_VISIBLE, &[ped, high, u64::from(!on)]) }?;
                Ok(format!("invisible {}", if on { "on" } else { "off" }))
            }
            Tune::NoRagdoll(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                // SAFETY: as above; both take the ped and whether it may ragdoll.
                unsafe { self.native(SET_PED_CAN_RAGDOLL, &[ped, high, u64::from(!on)]) }?;
                unsafe { self.native(SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT, &[ped, high, u64::from(!on)]) }?;
                Ok(format!("no ragdoll {}", if on { "on" } else { "off" }))
            }
            Tune::InfiniteAmmo(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                let active = on || NO_RELOAD.load(Ordering::Relaxed);
                // SAFETY: as above; SET_PED_INFINITE_AMMO_CLIP takes the ped and whether its clip is endless.
                unsafe { self.native(SET_PED_INFINITE_AMMO_CLIP, &[ped, high, u64::from(active)]) }?;
                Ok(format!("infinite ammo {}", if on { "on" } else { "off" }))
            }
            Tune::NoReload(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                let active = on || INFINITE_AMMO.load(Ordering::Relaxed);
                // SAFETY: as above; SET_PED_INFINITE_AMMO_CLIP keeps the clip full without reloading.
                unsafe { self.native(SET_PED_INFINITE_AMMO_CLIP, &[ped, high, u64::from(active)]) }?;
                Ok(format!("no reload {}", if on { "on" } else { "off" }))
            }
            Tune::VehicleGod(on) => {
                let [vehicle, high] = unsafe { self.vehicle_ref()? };
                // SAFETY: as above; SET_ENTITY_INVINCIBLE takes the vehicle's reference and on or off.
                unsafe { self.native(SET_ENTITY_INVINCIBLE, &[vehicle, high, u64::from(on)]) }?;
                Ok(format!("the vehicle is {}indestructible", if on { "" } else { "not " }))
            }
            Tune::Repair => {
                let [vehicle, high] = unsafe { self.vehicle_ref()? };
                // SAFETY: as above; SET_VEHICLE_FIXED takes the vehicle, the two healths a number.
                unsafe { self.native(SET_VEHICLE_FIXED, &[vehicle, high]) }?;
                unsafe { self.native(SET_VEHICLE_ENGINE_HEALTH, &[vehicle, high, u64::from(1000.0f32.to_bits())]) }?;
                unsafe { self.native(SET_VEHICLE_BODY_HEALTH, &[vehicle, high, u64::from(1000.0f32.to_bits())]) }?;
                Ok("the vehicle repaired".into())
            }
            Tune::Clean => {
                let [vehicle, high] = unsafe { self.vehicle_ref()? };
                // SAFETY: as above; SET_VEHICLE_DIRT_LEVEL takes the vehicle and its dirt (0 is clean).
                unsafe { self.native(SET_VEHICLE_DIRT_LEVEL, &[vehicle, high, u64::from(0.0f32.to_bits())]) }?;
                Ok("the vehicle washed".into())
            }
            Tune::Flip => {
                let [vehicle, high] = unsafe { self.vehicle_ref()? };
                // SAFETY: as above; PLACE_ENTITY_ON_GROUND_PROPERLY takes the entity and whether to set it there.
                unsafe { self.native(PLACE_ENTITY_ON_GROUND_PROPERLY, &[vehicle, high, 1]) }?;
                Ok("the vehicle put on the ground".into())
            }
            Tune::MoonGravity(on) => {
                // SAFETY: as above; SET_GRAVITY_LEVEL takes the level (1 is the low one).
                unsafe { self.native(SET_GRAVITY_LEVEL, &[u64::from(on)]) }?;
                Ok(format!("moon gravity {}", if on { "on" } else { "off" }))
            }
            Tune::NoTraffic(on) => {
                let multiplier = density(on);
                // SAFETY: as above; each takes a multiplier for this frame.
                unsafe { self.native(SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME, &[multiplier]) }?;
                unsafe { self.native(SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME, &[multiplier]) }?;
                unsafe { self.native(SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME, &[multiplier]) }?;
                Ok(format!("traffic {}", if on { "off" } else { "back" }))
            }
            Tune::NoPeds(on) => {
                // SAFETY: as above; SET_PED_DENSITY_MULTIPLIER_THIS_FRAME takes a multiplier for this frame.
                unsafe { self.native(SET_PED_DENSITY_MULTIPLIER_THIS_FRAME, &[density(on)]) }?;
                Ok(format!("pedestrians {}", if on { "off" } else { "back" }))
            }
            Tune::NoPolice(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                // SAFETY: as above; SET_POLICE_IGNORE_PLAYER takes the ped and whether the police ignore it.
                unsafe { self.native(SET_POLICE_IGNORE_PLAYER, &[ped, high, u64::from(on)]) }?;
                Ok(format!("the police ignore the player {}", if on { "on" } else { "off" }))
            }
            Tune::Seatbelt(on) => {
                let [ped, high] = unsafe { self.ped_ref()? };
                // SAFETY: as above; SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE takes the ped and the state (1: it cannot
                // be thrown out).
                unsafe { self.native(SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE, &[ped, high, u64::from(on)]) }?;
                Ok(format!("the seatbelt {}", if on { "on" } else { "off" }))
            }
            Tune::Boost(on) => {
                let [vehicle, high] = unsafe { self.vehicle_ref()? };
                // SAFETY: as above; MODIFY_VEHICLE_TOP_SPEED takes the vehicle and its top speed (a boost is half
                // again; off is the title's own).
                let speed = if on { 1.5f32 } else { 1.0f32 }.to_bits();
                unsafe { self.native(MODIFY_VEHICLE_TOP_SPEED, &[vehicle, high, u64::from(speed)]) }?;
                Ok(format!("the vehicle's boost {}", if on { "on" } else { "off" }))
            }
        }
    }

    /// What the runtime sees of the title now.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn info(&self, frame: u64) -> String {
        use std::fmt::Write as _;
        let mut s = format!(
            "info at update {frame}: hook thread {}, work thread {}, work ran at once {} times and later {} times\n",
            HOOK_THREAD.load(Ordering::Relaxed),
            WORK_THREAD.load(Ordering::Relaxed),
            RAN_AT_ONCE.load(Ordering::Relaxed),
            RAN_LATER.load(Ordering::Relaxed),
        );
        let ped = self.ped();
        // SAFETY: forwarded from this function's contract.
        let world = unsafe { self.world_position() };
        let _ = writeln!(
            s,
            "  player ped {ped:x?}, in the world {world:?}, position as the ped keeps it {:?}, forward {:?}",
            self.position(),
            self.forward()
        );
        // The global `player_context` reads: the vehicle the player is in, null on foot.
        let vehicle = self.at(Site::PlayerVehicle).and_then(mem::read_u64);
        let _ = writeln!(s, "  player's vehicle {vehicle:x?}");
        // SAFETY: forwarded from this function's contract.
        let wanted = ped.and_then(|ped| unsafe { self.wanted_level(ped) });
        let _ = writeln!(s, "  wanted level {wanted:?}, clock {:?}", self.clock());
        match self.weather() {
            Some(w) => {
                let names: Vec<String> = w
                    .hashes
                    .iter()
                    .map(|h| match WEATHER_NAMES.iter().find(|n| joaat(n) == *h) {
                        Some(name) => (*name).to_owned(),
                        None => format!("{h:08x}"),
                    })
                    .collect();
                let _ = writeln!(
                    s,
                    "  weather: {} types {names:?}, previous {}, next {}, forced {}",
                    w.hashes.len(),
                    w.prev,
                    w.next,
                    w.forced as i32
                );
            }
            None => s.push_str("  weather: the table does not read\n"),
        }
        if let Some(table) = self.at(Site::CheatTable) {
            let entries: Vec<String> = (0..places::CHEATS as usize)
                .map(|i| match mem::read_u64(table + i * 8) {
                    Some(v) if (self.base..self.base + self.size).contains(&(v as usize)) => {
                        format!("{:x}", v as usize - self.base)
                    }
                    Some(v) => format!("?{v:x}"),
                    None => "unreadable".into(),
                })
                .collect();
            let _ = writeln!(s, "  cheat handlers (offsets in the image): {entries:?}");
        }
        s.push_str(&format!("  not found: {:?}", self.sites.missing));
        s
    }

    /// Our work on the title's thread: what was asked, then what is kept up.
    ///
    /// # Safety
    /// On the title's thread, from the deferred call.
    unsafe fn work(&self) {
        let frame = FRAMES.load(Ordering::Relaxed);
        let asked: Vec<Request> = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
        for request in asked {
            // SAFETY: forwarded from this function's contract.
            match unsafe { self.perform(&request, frame) } {
                Ok(line) => log(&format!("update {frame}: {line}")),
                Err(why) => log(&format!("update {frame}: {request:?} not done: {why}")),
            }
        }
        let never = NEVER_WANTED.load(Ordering::Relaxed);
        if (SAMPLE.swap(false, Ordering::Relaxed) || never)
            && self.sites.has(WANTED_SITES)
            && let Some(ped) = self.ped()
        {
            // SAFETY: forwarded from this function's contract.
            let level = unsafe { self.wanted_level(ped) }.unwrap_or(-1);
            WANTED.store(level, Ordering::Relaxed);
            if never && level > 0 {
                // SAFETY: forwarded from this function's contract.
                if let Err(why) = unsafe { self.perform(&Request::Wanted(0), frame) } {
                    log(&format!("update {frame}: never wanted: {why}"));
                }
            }
        }
        if WORLD_ON.load(Ordering::Relaxed) && frame >= WORLD_AT.load(Ordering::Relaxed) + WORLD_EVERY {
            WORLD_AT.store(frame, Ordering::Relaxed);
            // SAFETY: forwarded from this function's contract.
            if let Some(place) = unsafe { self.world_position() } {
                *WORLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(place);
            }
        }
        if GOD.load(Ordering::Relaxed) && frame >= GOD_AT.load(Ordering::Relaxed) + GOD_EVERY {
            // SAFETY: forwarded from this function's contract.
            if let Err(why) = unsafe { self.perform(&Request::God(true), frame) } {
                log(&format!("update {frame}: god mode kept up: {why}"));
            }
        }
        // The multipliers of the two densities hold for the frame that sets them: set every frame while off is
        // asked. (A title that does not have them cannot have the toggle on: `available` dims it.)
        if NO_TRAFFIC.load(Ordering::Relaxed) {
            // SAFETY: forwarded from this function's contract.
            let _ = unsafe { self.tune(Tune::NoTraffic(true)) };
        }
        if NO_PEDS.load(Ordering::Relaxed) {
            // SAFETY: forwarded from this function's contract.
            let _ = unsafe { self.tune(Tune::NoPeds(true)) };
        }
        // SET_PED_MOVE_RATE_OVERRIDE resets every frame in RAGE, so re-apply every frame while FastRun/FastSwim is on.
        if FAST_RUN.load(Ordering::Relaxed) || FAST_SWIM.load(Ordering::Relaxed) {
            // SAFETY: forwarded from this function's contract.
            let _ = unsafe { self.tune(Tune::FastRun(FAST_RUN.load(Ordering::Relaxed))) };
        }
        if frame >= TUNE_AT.load(Ordering::Relaxed) + TUNE_EVERY {
            TUNE_AT.store(frame, Ordering::Relaxed);
            let kept = [
                (INVISIBLE.load(Ordering::Relaxed), Tune::Invisible(true)),
                (NO_RAGDOLL.load(Ordering::Relaxed), Tune::NoRagdoll(true)),
                (INFINITE_AMMO.load(Ordering::Relaxed) || NO_RELOAD.load(Ordering::Relaxed), Tune::InfiniteAmmo(true)),
                (VEHICLE_GOD.load(Ordering::Relaxed), Tune::VehicleGod(true)),
                (MOON_GRAVITY.load(Ordering::Relaxed), Tune::MoonGravity(true)),
                (NO_POLICE.load(Ordering::Relaxed), Tune::NoPolice(true)),
                (SEATBELT.load(Ordering::Relaxed), Tune::Seatbelt(true)),
                (BOOST.load(Ordering::Relaxed), Tune::Boost(true)),
            ];
            for (on, tune) in kept {
                if on {
                    // SAFETY: forwarded from this function's contract. Not logged: the ask that turned it on
                    // already reported one, and a ped made anew or a vehicle left makes one fail for a moment.
                    let _ = unsafe { self.tune(tune) };
                }
            }
        }
        if CLOCK_SYNC.load(Ordering::Relaxed) && self.sites.has(CLOCK_SITES) {
            let (hour, minute, second) = local_time();
            if self.clock().is_some_and(|(h, m, _)| (h, m) != (hour, minute)) {
                // SAFETY: forwarded from this function's contract.
                let _ = unsafe { self.perform(&Request::Time { hour, minute, second }, frame) };
            }
        }
        let mut warp = WARP.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((to, left)) = *warp {
            let mut bytes = [0u8; 12];
            for (i, v) in to.iter().enumerate() {
                bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            let written = self.ped().is_some_and(|ped| mem::write(ped + places::ENTITY_POSITION_AT, &bytes));
            if left <= 1 || !written {
                log(&format!("update {frame}: position write ended (written {written}); the ped is at {:?}", self.position()));
                *warp = None;
            } else {
                *warp = Some((to, left - 1));
            }
        }
    }
}

fn warp_allowed() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("PARADISEVI_GAME_ACTIONS_WARP").is_some_and(|v| v == "1"))
}

/// Whether a toggle that has to be kept up is on.
fn tuned_on() -> bool {
    FAST_RUN.load(Ordering::Relaxed)
        || FAST_SWIM.load(Ordering::Relaxed)
        || INVISIBLE.load(Ordering::Relaxed)
        || NO_RAGDOLL.load(Ordering::Relaxed)
        || INFINITE_AMMO.load(Ordering::Relaxed)
        || NO_RELOAD.load(Ordering::Relaxed)
        || VEHICLE_GOD.load(Ordering::Relaxed)
        || MOON_GRAVITY.load(Ordering::Relaxed)
        || NO_POLICE.load(Ordering::Relaxed)
        || SEATBELT.load(Ordering::Relaxed)
        || BOOST.load(Ordering::Relaxed)
}

/// Whether the title's thread has something of ours to do this frame.
fn work_waits(frame: u64) -> bool {
    // Never waits for the menu's thread: a queue it holds now is looked at next frame.
    let asked = QUEUE.try_lock().is_ok_and(|q| !q.is_empty());
    asked
        || SAMPLE.load(Ordering::Relaxed)
        || WARP.try_lock().is_ok_and(|w| w.is_some())
        // What is kept up is looked at twice a second or so.
        || (frame.is_multiple_of(30) && (NEVER_WANTED.load(Ordering::Relaxed) || CLOCK_SYNC.load(Ordering::Relaxed)))
        || (GOD.load(Ordering::Relaxed) && frame >= GOD_AT.load(Ordering::Relaxed) + GOD_EVERY)
        || (WORLD_ON.load(Ordering::Relaxed) && frame >= WORLD_AT.load(Ordering::Relaxed) + WORLD_EVERY)
        // The density multipliers and move-rate override are per-frame; the others are given again every `TUNE_EVERY`.
        || NO_TRAFFIC.load(Ordering::Relaxed)
        || NO_PEDS.load(Ordering::Relaxed)
        || FAST_RUN.load(Ordering::Relaxed)
        || FAST_SWIM.load(Ordering::Relaxed)
        || (tuned_on() && frame >= TUNE_AT.load(Ordering::Relaxed) + TUNE_EVERY)
}

/// How many of the title's updates apart god mode is given to the player again while it is on.
const GOD_EVERY: u64 = 60;

/// The title's update step calls this in place of its cheat input function.
extern "win64" fn frame_hook() {
    let Some(game) = GAME.get() else { return };
    // SAFETY: the title's own function, called where the title called it, with what it takes: nothing.
    unsafe { (game.cheats_update)() };
    let frame = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
    if BROKEN.load(Ordering::Relaxed) || !work_waits(frame) {
        return;
    }
    HOOK_THREAD.store(thread_id(), Ordering::Relaxed);
    let closure = Closure {
        data: TICKET.as_ptr().cast(),
        call: deferred,
        copy: copy_ticket,
        drop: drop_ticket,
    };
    IN_HOOK.store(true, Ordering::Relaxed);
    // SAFETY: the title's deferred call, as its cheat input function calls it for a typed cheat: the cheats'
    // queue and a closure of four words, which it copies before it returns.
    unsafe { (game.defer)(places::CHEAT_QUEUE, &closure) };
    IN_HOOK.store(false, Ordering::Relaxed);
}

/// What the title's queue calls: at once when the thread is not inside a parallel update, else at the queue's
/// next point of rest.
unsafe extern "win64" fn deferred(_ticket: *mut u32) {
    let Some(game) = GAME.get() else { return };
    if IN_HOOK.load(Ordering::Relaxed) {
        RAN_AT_ONCE.fetch_add(1, Ordering::Relaxed);
    } else {
        RAN_LATER.fetch_add(1, Ordering::Relaxed);
    }
    WORK_THREAD.store(thread_id(), Ordering::Relaxed);
    // SAFETY: this is the deferred call, on the title's thread.
    if catch_unwind(AssertUnwindSafe(|| unsafe { game.work() })).is_err() {
        BROKEN.store(true, Ordering::Relaxed);
        eprintln!("ParadiseVI: game actions: the runtime's work in the title failed; nothing more is done there");
    }
}

/// Copies the closure's argument into the title's queue.
unsafe extern "win64" fn copy_ticket(to: *mut u32, from: *const u32) {
    if !to.is_null() && !from.is_null() {
        // SAFETY: the queue's storage for one entry and our ticket: four bytes each.
        unsafe { to.write_unaligned(from.read_unaligned()) };
    }
}

unsafe extern "win64" fn drop_ticket(_ticket: *mut u32) {}

fn ask(request: Request) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_back(request);
}

/// Where the player's ped is, when the game actions are on and there is one: its place in the world when the natives
/// for it were found (read on the title's thread, the last one read; `None` until then), as the teleport takes it;
/// else the place as the ped keeps it (the title's own global, which its own position function reads). Never one of
/// them for the other.
pub fn position() -> Option<[f32; 3]> {
    let game = GAME.get()?;
    if WORLD_ON.load(Ordering::Relaxed) {
        return *WORLD.lock().unwrap_or_else(|e| e.into_inner());
    }
    game.position()
}

/// The horizontal direction the ped faces, as a unit vector.
pub fn heading() -> Option<[f32; 2]> {
    let v = GAME.get()?.forward()?;
    let len = (v[0] * v[0] + v[1] * v[1]).sqrt();
    (len > 1.0e-3).then(|| [v[0] / len, v[1] / len])
}

/// A teleport through the game actions: the title's own (SET_ENTITY_COORDS) when its natives were found, else the
/// experiment of writing the ped's position (`PARADISEVI_GAME_ACTIONS_WARP=1`); `None` when neither can be done.
pub fn warp(to: [f32; 3], hold_ms: u32) -> Option<Result<String, String>> {
    let game = GAME.get()?;
    if [PLAYER_PED_ID, SET_ENTITY_COORDS].iter().all(|&hash| game.natives.find(hash).is_some()) {
        return Some(game.ready(&[], true).map(|()| {
            ask(Request::Teleport { to });
            format!("asked the title to set the player at ({:.1}, {:.1}, {:.1})", to[0], to[1], to[2])
        }));
    }
    if !warp_allowed() {
        return None;
    }
    Some(game.ready(&[Site::PlayerPed], true).map(|()| {
        // About 30 updates a second.
        ask(Request::Warp { to, relative: false, frames: (hold_ms / 33).clamp(1, 600) });
        format!("asked the title's thread to write the ped's position ({:.1}, {:.1}, {:.1}); an experiment", to[0], to[1], to[2])
    }))
}

/// Whether the game actions run in this process (the title's code was found and its update step hooked).
pub fn on() -> bool {
    GAME.get().is_some()
}

/// Whether the title's executable has every one of `hashes`, with the line the menu shows if not.
fn has_natives(game: &Game, hashes: &[u64]) -> Result<(), String> {
    hashes
        .iter()
        .all(|&hash| game.natives.find(hash).is_some())
        .then_some(())
        .ok_or_else(|| "Not in this executable: the title's natives for it were not found.".to_owned())
}

fn available(id: &str) -> Option<Result<(), String>> {
    let game = GAME.get()?;
    Some(match id {
        "player.heal" => game.ready(CHEAT_SITES, true),
        "player.god" => game.ready(&[], true).and_then(|()| {
            [PLAYER_PED_ID, SET_ENTITY_INVINCIBLE]
                .iter()
                .all(|&hash| game.natives.find(hash).is_some())
                .then_some(())
                .ok_or_else(|| "Not in this executable: the title's natives for it were not found.".to_owned())
        }),
        "player.fast_run" | "player.fast_swim" => has_natives(&game, &[PLAYER_PED_ID, SET_PED_MOVE_RATE_OVERRIDE]),
        "player.invisible" => has_natives(&game, &[PLAYER_PED_ID, SET_ENTITY_VISIBLE]),
        "player.no_ragdoll" => has_natives(
            &game,
            &[PLAYER_PED_ID, SET_PED_CAN_RAGDOLL, SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT],
        ),
        "weapons.all" => {
            let (hash, collection) = *GIVE.lock().unwrap_or_else(|e| e.into_inner());
            (hash != 0 && collection != 0)
                .then_some(())
                .ok_or_else(|| "no weapon collection set; use `give <0xhash> 0x<collection>`".into())
                .and_then(|()| has_natives(&game, &[PLAYER_PED_ID, _GIVE_WEAPON_COLLECTION_TO_PED]))
        }
        "weapons.infinite_ammo" | "weapons.no_reload" => has_natives(&game, &[PLAYER_PED_ID, SET_PED_INFINITE_AMMO_CLIP]),
        "vehicle.repair" => has_natives(
            &game,
            &[
                PLAYER_PED_ID,
                GET_VEHICLE_PED_IS_USING,
                SET_VEHICLE_FIXED,
                SET_VEHICLE_ENGINE_HEALTH,
                SET_VEHICLE_BODY_HEALTH,
            ],
        ),
        "vehicle.clean" => {
            has_natives(&game, &[PLAYER_PED_ID, GET_VEHICLE_PED_IS_USING, SET_VEHICLE_DIRT_LEVEL])
        }
        "vehicle.flip" => {
            has_natives(&game, &[PLAYER_PED_ID, GET_VEHICLE_PED_IS_USING, PLACE_ENTITY_ON_GROUND_PROPERLY])
        }
        "vehicle.god" => has_natives(
            &game,
            &[PLAYER_PED_ID, GET_VEHICLE_PED_IS_USING, SET_ENTITY_INVINCIBLE],
        ),
        "world.moon_gravity" => has_natives(&game, &[SET_GRAVITY_LEVEL]),
        "world.no_traffic" => has_natives(
            &game,
            &[
                SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
                SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
                SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
            ],
        ),
        "world.no_peds" => has_natives(&game, &[SET_PED_DENSITY_MULTIPLIER_THIS_FRAME]),
        "world.no_police" => has_natives(&game, &[PLAYER_PED_ID, SET_POLICE_IGNORE_PLAYER]),
        "vehicle.seatbelt" => has_natives(&game, &[PLAYER_PED_ID, SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE]),
        "vehicle.boost" => has_natives(&game, &[PLAYER_PED_ID, GET_VEHICLE_PED_IS_USING, MODIFY_VEHICLE_TOP_SPEED]),
        "vehicle.spawn_inside" => has_natives(&game, &[GET_PLAYERS_LAST_VEHICLE, PLAYER_PED_ID, SET_PED_INTO_VEHICLE]),
        id if SPAWNS.contains(&id) => game.ready(CHEAT_SITES, true),
        "player.wanted" | "player.clear_wanted" | "player.never_wanted" => game.ready(WANTED_SITES, true),
        "time.hour" | "time.forward" | "time.back" | "time.system" => game.ready(CLOCK_SITES, false),
        "time.paused" => game.ready(PAUSE_SITES, false),
        "weather.type" | "weather.freeze" => game.ready(WEATHER_SITES, false).and_then(|()| {
            game.weather().map(|_| ()).ok_or_else(|| "Not yet: the title's weather types are not loaded.".to_owned())
        }),
        _ => return None,
    })
}

fn value(id: &str) -> Option<Value> {
    let game = GAME.get()?;
    Some(match id {
        "player.wanted" => {
            // Read on the title's thread at its next update; shown from then on.
            SAMPLE.store(true, Ordering::Relaxed);
            Value::Number(f64::from(WANTED.load(Ordering::Relaxed).max(0)))
        }
        "player.never_wanted" => Value::Bool(NEVER_WANTED.load(Ordering::Relaxed)),
        "player.god" => Value::Bool(GOD.load(Ordering::Relaxed)),
        "player.fast_run" => Value::Bool(FAST_RUN.load(Ordering::Relaxed)),
        "player.fast_swim" => Value::Bool(FAST_SWIM.load(Ordering::Relaxed)),
        "player.invisible" => Value::Bool(INVISIBLE.load(Ordering::Relaxed)),
        "player.no_ragdoll" => Value::Bool(NO_RAGDOLL.load(Ordering::Relaxed)),
        "weapons.infinite_ammo" => Value::Bool(INFINITE_AMMO.load(Ordering::Relaxed)),
        "weapons.no_reload" => Value::Bool(NO_RELOAD.load(Ordering::Relaxed)),
        "vehicle.god" => Value::Bool(VEHICLE_GOD.load(Ordering::Relaxed)),
        "world.moon_gravity" => Value::Bool(MOON_GRAVITY.load(Ordering::Relaxed)),
        "world.no_traffic" => Value::Bool(NO_TRAFFIC.load(Ordering::Relaxed)),
        "world.no_peds" => Value::Bool(NO_PEDS.load(Ordering::Relaxed)),
        "world.no_police" => Value::Bool(NO_POLICE.load(Ordering::Relaxed)),
        "vehicle.seatbelt" => Value::Bool(SEATBELT.load(Ordering::Relaxed)),
        "vehicle.boost" => Value::Bool(BOOST.load(Ordering::Relaxed)),
        "vehicle.spawn_inside" => Value::Bool(SPAWN_INSIDE.load(Ordering::Relaxed)),
        "time.hour" => Value::Number(f64::from(game.clock().map_or(0, |(hour, _, _)| hour))),
        "time.paused" => {
            let paused = game.at(Site::ClockPaused).and_then(|at| mem::read_vec(at, 1));
            Value::Bool(paused.is_some_and(|b| b[0] != 0))
        }
        "time.system" => Value::Bool(CLOCK_SYNC.load(Ordering::Relaxed)),
        "weather.type" => {
            let shown = game.weather().and_then(|w| {
                let hash = *w.hashes.get(w.next as usize)?;
                WEATHER_NAMES.iter().position(|name| joaat(name) == hash)
            });
            Value::Index(shown.unwrap_or(0))
        }
        "weather.freeze" => Value::Bool(game.weather().is_some_and(|w| w.forced != u32::MAX)),
        _ => return None,
    })
}

fn apply(id: &str, value: Value) -> Option<Result<Option<String>, String>> {
    let game = GAME.get()?;
    let asked = |request: Request, line: String| -> Result<Option<String>, String> {
        ask(request);
        Ok(Some(line))
    };
    Some(match (id, value) {
        ("player.heal", _) => asked(
            Request::Cheat(CHEAT_HEALTH),
            "Asked the title for its own health cheat.".into(),
        ),
        (id, _) if SPAWNS.contains(&id) => {
            let number = CHEAT_VEHICLES + SPAWNS.iter().position(|s| *s == id).unwrap_or(0) as u32;
            asked(
                Request::SpawnCheat(number),
                format!("Asked the title to spawn the vehicle of its cheat {number} directly."),
            )
        }
        ("player.wanted", Value::Number(level)) => {
            let level = level.round().clamp(0.0, 6.0) as i32;
            // Shown at once; the title's answer replaces it at its next update.
            WANTED.store(level, Ordering::Relaxed);
            asked(Request::Wanted(level), format!("Asked for wanted level {level}."))
        }
        ("player.clear_wanted", _) => asked(Request::Wanted(0), "Asked for the wanted level to be cleared.".into()),
        ("player.god", Value::Bool(on)) => {
            // Shown at once; kept up on the title's thread while on.
            GOD.store(on, Ordering::Relaxed);
            asked(
                Request::God(on),
                if on { "God mode: the title is asked to make the player invincible." } else { "God mode off." }.into(),
            )
        }
        ("player.never_wanted", Value::Bool(on)) => {
            NEVER_WANTED.store(on, Ordering::Relaxed);
            Ok(Some(if on { "The wanted level is cleared whenever it rises." } else { "The wanted level is the title's again." }.into()))
        }
        ("player.fast_run", Value::Bool(on)) => {
            FAST_RUN.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::FastRun(on)), format!("Fast run {}.", if on { "on" } else { "off" }))
        }
        ("player.fast_swim", Value::Bool(on)) => {
            FAST_SWIM.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::FastSwim(on)), format!("Fast swim {}.", if on { "on" } else { "off" }))
        }
        ("player.invisible", Value::Bool(on)) => {
            INVISIBLE.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::Invisible(on)), format!("Invisible {}.", if on { "on" } else { "off" }))
        }
        ("player.no_ragdoll", Value::Bool(on)) => {
            NO_RAGDOLL.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::NoRagdoll(on)), format!("No ragdoll {}.", if on { "on" } else { "off" }))
        }
        ("weapons.all", _) => {
            let (hash, collection) = *GIVE.lock().unwrap_or_else(|e| e.into_inner());
            asked(
                Request::GiveWeapon { hash, collection },
                format!("Asked the title to give the player weapon {hash:#x} of collection {collection:#x}."),
            )
        }
        ("weapons.infinite_ammo", Value::Bool(on)) => {
            INFINITE_AMMO.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::InfiniteAmmo(on)), format!("Infinite ammo {}.", if on { "on" } else { "off" }))
        }
        ("weapons.no_reload", Value::Bool(on)) => {
            NO_RELOAD.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::NoReload(on)), format!("No reload {}.", if on { "on" } else { "off" }))
        }
        ("vehicle.god", Value::Bool(on)) => {
            VEHICLE_GOD.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::VehicleGod(on)), format!("The vehicle is {}indestructible.", if on { "" } else { "not " }))
        }
        ("world.moon_gravity", Value::Bool(on)) => {
            MOON_GRAVITY.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::MoonGravity(on)), format!("Moon gravity {}.", if on { "on" } else { "off" }))
        }
        ("world.no_traffic", Value::Bool(on)) => {
            NO_TRAFFIC.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::NoTraffic(on)), format!("Traffic {}.", if on { "off" } else { "back" }))
        }
        ("world.no_peds", Value::Bool(on)) => {
            NO_PEDS.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::NoPeds(on)), format!("Pedestrians {}.", if on { "off" } else { "back" }))
        }
        ("world.no_police", Value::Bool(on)) => {
            NO_POLICE.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::NoPolice(on)), format!("The police ignore the player {}.", if on { "on" } else { "off" }))
        }
        ("vehicle.repair", _) => asked(Request::Tune(Tune::Repair), "Asked the title to repair the vehicle.".into()),
        ("vehicle.clean", _) => asked(Request::Tune(Tune::Clean), "Asked the title to wash the vehicle.".into()),
        ("vehicle.flip", _) => asked(Request::Tune(Tune::Flip), "Asked the title to put the vehicle on the ground.".into()),
        ("vehicle.seatbelt", Value::Bool(on)) => {
            SEATBELT.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::Seatbelt(on)), format!("Seatbelt {}.", if on { "on" } else { "off" }))
        }
        ("vehicle.boost", Value::Bool(on)) => {
            BOOST.store(on, Ordering::Relaxed);
            asked(Request::Tune(Tune::Boost(on)), format!("Speed boost {}.", if on { "on" } else { "off" }))
        }
        ("vehicle.spawn_inside", Value::Bool(on)) => {
            SPAWN_INSIDE.store(on, Ordering::Relaxed);
            Ok(Some(if on { "Spawned vehicles will be entered at once." } else { "Spawned vehicles stay where they are put." }.into()))
        }
        ("time.hour", Value::Number(hour)) => {
            let hour = (hour.round() as i32).rem_euclid(24);
            asked(Request::Hour(hour), format!("Asked for {hour}:00."))
        }
        ("time.forward", _) => asked(Request::Hours(1), "Asked for an hour on.".into()),
        ("time.back", _) => asked(Request::Hours(-1), "Asked for an hour back.".into()),
        ("time.paused", Value::Bool(on)) => asked(
            Request::ClockPaused(on),
            if on { "Asked for the clock to stop." } else { "Asked for the clock to run." }.into(),
        ),
        ("time.system", Value::Bool(on)) => {
            CLOCK_SYNC.store(on, Ordering::Relaxed);
            Ok(Some(if on { "The time of day follows the PC's clock." } else { "The time of day is the title's again." }.into()))
        }
        ("weather.type", Value::Index(choice)) => {
            let Some(name) = WEATHER_NAMES.get(choice) else { return Some(Err("No such weather.".into())) };
            match game.weather().map(|w| (index_of(&w.hashes, joaat(name)), w.hashes.len())) {
                Some((Some(index), _)) => asked(Request::Weather(index as u32), format!("Asked for {name}.")),
                Some((None, count)) => Err(format!("The title has no weather type named {name} (it has {count} types).")),
                None => Err("The title's weather types are not loaded.".into()),
            }
        }
        ("weather.freeze", Value::Bool(on)) => asked(
            if on { Request::WeatherFreeze } else { Request::WeatherFree },
            if on { "Asked for the weather to stay as it is." } else { "Asked for the weather to run again." }.into(),
        ),
        _ => return None,
    })
}

/// Runs `PARADISEVI_GAME_ACTIONS_RUN` on a thread of its own, which only queues.
fn run_script(script: Vec<(f32, Command)>) {
    let spawned = std::thread::Builder::new().name("paradisevi-game-actions".into()).spawn(move || {
        let start = std::time::Instant::now();
        for (at, command) in script {
            let wait = Duration::from_secs_f32(at).saturating_sub(start.elapsed());
            std::thread::sleep(wait);
            let request = match command {
                Command::Do(request) => request,
                Command::WeatherNamed(name) => {
                    let found = GAME.get().and_then(Game::weather).and_then(|w| index_of(&w.hashes, joaat(&name)));
                    match found {
                        Some(index) => Request::Weather(index as u32),
                        None => {
                            log(&format!("at {at} s: the title has no weather type named {name}"));
                            continue;
                        }
                    }
                }
            };
            log(&format!("at {at} s: asking {request:?} (updates so far: {})", FRAMES.load(Ordering::Relaxed)));
            ask(request);
        }
    });
    if spawned.is_err() {
        log("the script's thread could not be started");
    }
}

/// With `PARADISEVI_GAME_ACTIONS=1`: finds the title's code in the image just mapped, hooks its cheat update and
/// lends the menu the actions. Nothing is changed in the title otherwise. Gives what it found of the title (for
/// who else reads it: `player_context`), `None` when it did not look.
///
/// # Safety
/// `base` is the title's executable `info` describes, mapped, and none of its code runs yet.
pub unsafe fn install(base: usize, info: &paradisevi_pe::ImageInfo) -> Option<Sites> {
    if !places::wanted() {
        return None;
    }
    // SAFETY: forwarded from this function's contract; the hook is a function of this program.
    let (sites, hooked) = unsafe { places::install(base, info, frame_hook as extern "win64" fn() as usize) };
    let found = sites.clone();
    start(base, info, sites, hooked);
    Some(found)
}

/// The rest of [`install`]: the actions, when the hook is in.
fn start(base: usize, info: &paradisevi_pe::ImageInfo, sites: Sites, hooked: Result<(), String>) {
    for line in &sites.missing {
        println!("game actions   not found: {line}");
    }
    if let Err(why) = hooked {
        println!("game actions   off: {why}");
        return;
    }
    let (Some(update), Some(defer)) = (sites.get(Site::CheatsUpdate), sites.get(Site::Defer)) else {
        return;
    };
    let game = Game {
        base,
        size: info.size_of_image as usize,
        // SAFETY: the addresses of the title's functions, found by their patterns.
        cheats_update: unsafe { std::mem::transmute::<usize, unsafe extern "win64" fn()>(base + update) },
        // SAFETY: as above.
        defer: unsafe {
            std::mem::transmute::<usize, unsafe extern "win64" fn(u32, *const Closure)>(base + defer)
        },
        sites,
        // SAFETY: `install`'s contract (the only caller): the mapped image, none of its code running yet.
        natives: unsafe { natives::find(base, info) },
    };
    println!(
        "game actions   natives: {} found by their handlers ({} hashes at two handlers, {} shapes outside a function)",
        game.natives.len(),
        game.natives.repeated,
        game.natives.unplaced
    );
    let natives_line = format!(
        "natives: {} found by their handlers; PLAYER_PED_ID {}, SET_ENTITY_INVINCIBLE {}, SET_ENTITY_COORDS {}, GET_ENTITY_COORDS {}, CLEAR_PLAYER_WANTED_LEVEL {}",
        game.natives.len(),
        if game.natives.find(PLAYER_PED_ID).is_some() { "found" } else { "NOT FOUND" },
        if game.natives.find(SET_ENTITY_INVINCIBLE).is_some() { "found" } else { "NOT FOUND" },
        if game.natives.find(SET_ENTITY_COORDS).is_some() { "found" } else { "NOT FOUND" },
        if game.natives.find(GET_ENTITY_COORDS).is_some() { "found" } else { "NOT FOUND" },
        if game.natives.find(CLEAR_PLAYER_WANTED_LEVEL).is_some() { "found" } else { "NOT FOUND" },
    );
    println!("game actions   {natives_line}");
    log(&natives_line);
    WORLD_ON.store(
        [PLAYER_PED_ID, GET_ENTITY_COORDS].iter().all(|&hash| game.natives.find(hash).is_some()),
        Ordering::Relaxed,
    );
    println!(
        "game actions   on ({}=1): the title's cheat update is hooked; {} of {} things found; log in {}",
        places::ENV,
        game.sites.count(),
        places::SITES,
        out_dir().display()
    );
    if GAME.set(game).is_err() {
        return;
    }
    paradisevi_menu::knobs::provide_game(paradisevi_menu::knobs::GameHook { available, value, apply });
    if let Ok(text) = std::env::var("PARADISEVI_GAME_ACTIONS_RUN") {
        match parse_script(&text) {
            Ok(script) => run_script(script),
            Err(why) => println!("game actions   PARADISEVI_GAME_ACTIONS_RUN not used: {why}"),
        }
    }
}

#[cfg(test)]
mod spawn_tests {
    use super::{CallContext, call_native, cheat_key, model_key, murmur3_x64_128_low, spawn_call_target};

    /// Writes the sum of its arguments, their count and whether both slot arrays are 16-byte aligned (0) into
    /// its first three result slots, as a native handler writes its results.
    unsafe extern "win64" fn adder(context: *mut CallContext) {
        // SAFETY: `call_native`'s context and slots, alive through the call.
        unsafe {
            let c = &*context;
            let args = std::slice::from_raw_parts(c.args, c.count as usize);
            *c.ret = args.iter().sum();
            *c.ret.add(1) = c.count as u64;
            *c.ret.add(2) = (c.args as usize % 16 + c.ret as usize % 16) as u64;
        }
    }

    #[test]
    fn a_native_call_hands_its_handler_the_slots_and_the_count() {
        // SAFETY: a handler of this test's, which takes one call context.
        let out = unsafe { call_native(adder as unsafe extern "win64" fn(*mut CallContext) as usize, &[1, 2, 3]) };
        assert_eq!(out, [6, 3, 0, 0]);
        // SAFETY: as above.
        let none = unsafe { call_native(adder as unsafe extern "win64" fn(*mut CallContext) as usize, &[]) };
        assert_eq!(none, [0, 0, 0, 0]);
    }

    #[test]
    fn model_keys_are_murmur3_x64_128_of_the_lower_cased_name() {
        // The algorithm's published vectors (seed 0, h1): no tail, a tail of five, two blocks and a tail of 11.
        assert_eq!(murmur3_x64_128_low(b""), 0);
        assert_eq!(murmur3_x64_128_low(b"hello"), 0xcbd8_a7b3_41bd_9b02);
        assert_eq!(murmur3_x64_128_low(b"The quick brown fox jumps over the lazy dog"), 0xe34b_bc7b_bc07_1b6c);
        // A block and a tail of three.
        assert_eq!(murmur3_x64_128_low(b"0123456789abcdefXYZ"), 0x99d3_7502_6c4a_901d);
        assert_eq!(model_key("The quick brown fox jumps over the lazy dog"), 0xbce4_e9fe_e2ad_86b3);
        assert_eq!(model_key("SANCHEZ"), model_key("sanchez"));
    }

    #[test]
    fn a_vehicle_cheat_hands_its_model_key() {
        // sub rsp, 28h; mov rcx, imm64; call rel32.
        let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0x48, 0xB9];
        code.extend_from_slice(&0xdead_beef_1234_5678u64.to_le_bytes());
        code.push(0xE8);
        code.extend_from_slice(&0x40i32.to_le_bytes());
        assert_eq!(cheat_key(&code), Some(0xdead_beef_1234_5678));
        // The same after a state check, as cheats 7 and 10 have it.
        let mut late = vec![0x48, 0x83, 0xEC, 0x28, 0x80, 0x3D, 1, 2, 3, 4, 0x00, 0x75, 0x18];
        late.extend_from_slice(&code[4..]);
        assert_eq!(cheat_key(&late), Some(0xdead_beef_1234_5678));
        // Not the form: another register, no call after the load, or too few bytes.
        let mut other = code.clone();
        other[5] = 0xBA;
        assert_eq!(cheat_key(&other), None);
        let mut no_call = code.clone();
        no_call[14] = 0x90;
        assert_eq!(cheat_key(&no_call), None);
        assert_eq!(cheat_key(&code[..13]), None);
    }

    #[test]
    fn a_vehicle_cheat_gives_the_spawn_it_calls() {
        // sub rsp, 28h; mov rcx, imm64; call rel32 (+0x40), from a handler at 0x1000.
        let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0x48, 0xB9, 1, 2, 3, 4, 5, 6, 7, 8, 0xE8];
        code.extend_from_slice(&0x40i32.to_le_bytes());
        assert_eq!(spawn_call_target(&code, 0x1000), Some(0x1000 + 19 + 0x40));
        // A call backwards.
        code[15..19].copy_from_slice(&(-0x200i32).to_le_bytes());
        assert_eq!(spawn_call_target(&code, 0x1000), Some(0x1000 + 19 - 0x200));
        // Not the form: another register, a jump in place of the call, or too few bytes.
        let mut other = code.clone();
        other[5] = 0xBA;
        assert_eq!(spawn_call_target(&other, 0x1000), None);
        let mut jump = code.clone();
        jump[14] = 0xE9;
        assert_eq!(spawn_call_target(&jump, 0x1000), None);
        assert_eq!(spawn_call_target(&code[..18], 0x1000), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_hash_as_the_title_hashes_them() {
        assert_eq!(joaat("a"), 0xca2e9442);
        // The two weather names the title's own code asks for by hash.
        assert_eq!(joaat("RAIN"), 0x54a69840);
        assert_eq!(joaat("rain"), joaat("RAIN"));
        assert_eq!(joaat("SNOW"), 0xefb6eff6);
        // The menu's nine choices have nine different names.
        let mut hashes: Vec<u32> = WEATHER_NAMES.iter().map(|n| joaat(n)).collect();
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), WEATHER_NAMES.len());
    }

    #[test]
    fn a_weather_choice_is_found_by_its_name_in_the_titles_table() {
        let table = [joaat("CLEAR"), 0x1234_5678, joaat("RAIN"), joaat("THUNDER")];
        assert_eq!(index_of(&table, joaat("RAIN")), Some(2));
        assert_eq!(index_of(&table, joaat("Thunder")), Some(3));
        assert_eq!(index_of(&table, joaat("SMOG")), None);
        assert_eq!(index_of(&[], joaat("RAIN")), None);
    }

    #[test]
    fn the_spawn_items_are_the_nine_vehicle_cheats() {
        assert_eq!(SPAWNS.len() as u32, places::CHEATS - CHEAT_VEHICLES);
        const { assert!(CHEAT_HEALTH < CHEAT_VEHICLES) };
        // The menu's own ids, each once.
        let pages = paradisevi_menu::tree::pages();
        let ids: Vec<&str> = pages.iter().flat_map(|p| p.items.iter().map(|i| i.id)).collect();
        for id in SPAWNS {
            assert_eq!(ids.iter().filter(|i| **i == id).count(), 1, "{id}");
        }
        for id in [
            "player.heal",
            "player.wanted",
            "player.clear_wanted",
            "player.never_wanted",
            "time.hour",
            "time.forward",
            "time.back",
            "time.paused",
            "time.system",
            "weather.type",
            "weather.freeze",
        ] {
            assert!(ids.contains(&id), "{id}");
        }
    }

    #[test]
    fn script_commands_read() {
        let d = |r| Ok(Command::Do(r));
        assert_eq!(parse_command("info"), d(Request::Info));
        assert_eq!(parse_command(" cheat 2 "), d(Request::Cheat(2)));
        assert_eq!(parse_command("wanted 3"), d(Request::Wanted(3)));
        assert_eq!(parse_command("time 12"), d(Request::Time { hour: 12, minute: 0, second: 0 }));
        assert_eq!(parse_command("time 7 30 15"), d(Request::Time { hour: 7, minute: 30, second: 15 }));
        assert_eq!(parse_command("hours -2"), d(Request::Hours(-2)));
        assert_eq!(parse_command("pause 1"), d(Request::ClockPaused(true)));
        assert_eq!(parse_command("pause 0"), d(Request::ClockPaused(false)));
        assert_eq!(parse_command("weather 4"), d(Request::Weather(4)));
        assert_eq!(parse_command("weather free"), d(Request::WeatherFree));
        assert_eq!(parse_command("weather freeze"), d(Request::WeatherFreeze));
        assert_eq!(parse_command("weather RAIN"), Ok(Command::WeatherNamed("RAIN".into())));
        assert_eq!(
            parse_command("nudge 0 0 1.5"),
            d(Request::Warp { to: [0.0, 0.0, 1.5], relative: true, frames: 30 })
        );
        assert_eq!(
            parse_command("nudge 1 2 3 5000"),
            d(Request::Warp { to: [1.0, 2.0, 3.0], relative: true, frames: 600 })
        );
        assert_eq!(parse_command("spawn Sanchez"), d(Request::Spawn(model_key("sanchez"))));
        assert_eq!(parse_command("spawncheat 7"), d(Request::SpawnCheat(7)));
        assert_eq!(parse_command("spawn 0x10d3"), d(Request::Spawn(0x10d3)));
        assert_eq!(parse_command("god 1"), d(Request::God(true)));
        assert_eq!(parse_command("god 0"), d(Request::God(false)));
        assert_eq!(parse_command("teleport 1 2.5 -3"), d(Request::Teleport { to: [1.0, 2.5, -3.0] }));
        assert_eq!(parse_command("fastrun 1"), d(Request::Tune(Tune::FastRun(true))));
        assert_eq!(parse_command("invisible 1"), d(Request::Tune(Tune::Invisible(true))));
        assert_eq!(parse_command("ragdoll 0"), d(Request::Tune(Tune::NoRagdoll(false))));
        assert_eq!(parse_command("infammo 0"), d(Request::Tune(Tune::InfiniteAmmo(false))));
        assert_eq!(parse_command("vehgod 1"), d(Request::Tune(Tune::VehicleGod(true))));
        assert_eq!(parse_command("repair"), d(Request::Tune(Tune::Repair)));
        assert_eq!(parse_command("moongravity 1"), d(Request::Tune(Tune::MoonGravity(true))));
        assert_eq!(parse_command("notraffic 0"), d(Request::Tune(Tune::NoTraffic(false))));
        assert_eq!(parse_command("give 0x338DA2FB7665FB50 0x0"), d(Request::GiveWeapon { hash: 0x338D_A2FB_7665_FB50, collection: 0 }));
        assert_eq!(parse_command("give 0x1234567890ABCDEF 0xFEDCBA9876543210"), d(Request::GiveWeapon { hash: 0x1234_5678_90AB_CDEF, collection: 0xFEDC_BA98_7654_3210 }));
        assert_eq!(parse_command("lift 4"), d(Request::Lift(4.0)));
        assert_eq!(parse_command("native 0x6471F11FF69D8A77"), d(Request::Native { hash: 0x6471_F11F_F69D_8A77, args: vec![] }));
        assert_eq!(
            parse_command("native 0x10 1 -1 0xff"),
            d(Request::Native { hash: 0x10, args: vec![1, u64::MAX, 0xff] })
        );
        for wrong in [
            "", "fly", "cheat", "cheat x", "cheat -1", "wanted", "time", "weather", "nudge 1 2", "nudge 1 2 nan", "spawn",
            "spawn 0xzz", "spawncheat", "god", "native", "native 10", "native 0x10 x", "teleport 1 2", "teleport 1 2 inf",
            "fastrun", "fastrun x", "ragdoll", "infammo", "vehgod", "repair 1", "clean 1", "flip 1", "moongravity", "notraffic",
            "give",
        ] {
            assert!(parse_command(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_script_is_times_and_commands() {
        let script = parse_script("90:info; 95.5: time 12 0 0 ;100:weather RAIN;").unwrap();
        assert_eq!(script.len(), 3);
        assert_eq!(script[0], (90.0, Command::Do(Request::Info)));
        assert_eq!(script[1].0, 95.5);
        assert_eq!(script[2].1, Command::WeatherNamed("RAIN".into()));
        assert!(parse_script("").unwrap().is_empty());
        for wrong in ["info", "x:info", "-1:info", "5:fly", "5"] {
            assert!(parse_script(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn times_of_day_are_checked() {
        assert!(valid_time(0, 0, 0) && valid_time(23, 59, 59));
        assert!(!valid_time(24, 0, 0) && !valid_time(-1, 0, 0) && !valid_time(0, 60, 0) && !valid_time(0, 0, 60));
        let (hour, minute, second) = local_time();
        assert!(valid_time(hour, minute, second));
    }

    /// The deferred call's three functions as the title's queue uses them: the argument copied into storage
    /// of the queue's, and the work a no-op while no title is there.
    #[test]
    fn the_closure_copies_its_ticket_and_does_nothing_without_a_title() {
        let closure = Closure {
            data: TICKET.as_ptr().cast(),
            call: deferred,
            copy: copy_ticket,
            drop: drop_ticket,
        };
        assert_eq!(std::mem::size_of::<Closure>(), 32);
        TICKET.store(0x1122_3344, Ordering::Relaxed);
        let mut storage = [0u32; 4];
        // SAFETY: our own functions on our own memory, as the queue calls them.
        unsafe {
            (closure.copy)(storage.as_mut_ptr(), closure.data);
            (closure.copy)(std::ptr::null_mut(), closure.data);
            if GAME.get().is_none() {
                (closure.call)(storage.as_mut_ptr());
            }
            (closure.drop)(storage.as_mut_ptr());
        }
        assert_eq!(storage[0], 0x1122_3344);
        assert!(available("player.wanted").is_none() || on());
    }
}
