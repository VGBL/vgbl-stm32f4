/*
    Builds the bootloader partition

        cargo xtask build [--static] [--release]

    Copyup (default): copyup (padded to its reservation), then a CopyupHeader, then the RAM-linked bootloader segment.
    Static: the bootloader links at the start of flash, so its loadable bytes are the whole partition.
*/

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use bootutil::elf::{Elf, load};
use vgbl::segment::CopyupHeader;

const USAGE: &str = "usage: cargo xtask build [--static] [--release] | image --application <segment.bin> [--static] [--release]";

const TARGET: &str = "thumbv7em-none-eabihf";

/// Package names, which are also the binary names
const BOOTLOADER: &str = "vgbl-stm32f4-bootloader";
const COPYUP: &str = "vgbl-stm32f4-copyup";

const FLASH_BASE: u32 = 0x0800_0000;

/// Flash reserved for copyup. Must match copyup/copyup.x
const COPYUP_SIZE: usize = 1024;

/// The bootloader partition is sector 0
const PARTITION_SIZE: usize = (bootutil::SLOT - FLASH_BASE) as usize;

/// Fill for gaps, matching erased flash
const ERASED: u8 = 0xFF;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (command, flags) = args.split_first().ok_or(USAGE)?;
    if command != "build" && command != "image" {
        return Err(USAGE.into());
    }

    let mut static_ = false;
    let mut release = false;
    let mut application = None;
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        match flag.as_str() {
            "--application" => {
                application = Some(flags.next().ok_or("--application needs a segment path")?)
            }
            "--static" => static_ = true,
            "--release" => release = true,
            _ => return Err(format!("unknown flag {flag}\n{USAGE}")),
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let target_dir = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let out_dir = target_dir
        .join(TARGET)
        .join(if release { "release" } else { "debug" });

    if command == "image" && application.is_none() {
        return Err("image requires --application <segment.bin>".into());
    }
    if command == "build" && application.is_some() {
        return Err("--application requires the image command".into());
    }

    let (partition, name) = if static_ {
        cargo_build(root, BOOTLOADER, &["--features", "static"], release)?;
        let bootloader = load(&out_dir.join(BOOTLOADER), PARTITION_SIZE)?;
        if bootloader.base != FLASH_BASE {
            return Err(format!(
                "bootloader links at {:#010x}, expected {FLASH_BASE:#010x}",
                bootloader.base
            ));
        }
        (bootloader.bytes, "partition-static.bin")
    } else {
        cargo_build(root, COPYUP, &[], release)?;
        cargo_build(root, BOOTLOADER, &[], release)?;
        let copyup = load(&out_dir.join(COPYUP), COPYUP_SIZE)?;
        let bootloader = load(&out_dir.join(BOOTLOADER), PARTITION_SIZE)?;
        (assemble_copyup(copyup, bootloader)?, "partition.bin")
    };

    if partition.len() > PARTITION_SIZE {
        return Err(format!(
            "partition is {} bytes, limit is {PARTITION_SIZE}",
            partition.len()
        ));
    }

    let path = out_dir.join(name);
    fs::write(&path, &partition).map_err(|e| format!("writing {}: {e}", path.display()))?;
    println!(
        "{}: {} of {PARTITION_SIZE} bytes",
        path.display(),
        partition.len()
    );
    println!(
        "flash with: probe-rs download --chip STM32F446RETx --binary-format bin --base-address {FLASH_BASE:#010x} {}",
        path.display()
    );
    if let Some(application) = application {
        let bytes = fs::read(application).map_err(|e| format!("reading application: {e}"))?;
        let image = assemble_image(partition, &bytes)?;
        let image_path = out_dir.join(if static_ {
            "image-static.bin"
        } else {
            "image.bin"
        });
        fs::write(&image_path, &image).map_err(|e| e.to_string())?;
        println!(
            "{}: {} bytes; flash at {FLASH_BASE:#010x}",
            image_path.display(),
            image.len()
        );
    }
    Ok(())
}

fn cargo_build(root: &Path, package: &str, extra: &[&str], release: bool) -> Result<(), String> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .current_dir(root)
        .args(["build", "--package", package, "--target", TARGET])
        .args(extra);
    if release {
        command.arg("--release");
    }

    let status = command
        .status()
        .map_err(|e| format!("running cargo: {e}"))?;
    if !status.success() {
        return Err(format!("building {package} failed"));
    }
    Ok(())
}

fn assemble_copyup(copyup: Elf, bootloader: Elf) -> Result<Vec<u8>, String> {
    if copyup.base != FLASH_BASE {
        return Err(format!(
            "copyup links at {:#010x}, expected {FLASH_BASE:#010x}",
            copyup.base
        ));
    }
    if copyup.bytes.len() > COPYUP_SIZE {
        return Err(format!(
            "copyup is {} bytes, reservation is {COPYUP_SIZE}",
            copyup.bytes.len()
        ));
    }

    // Copyup copies whole words
    let mut segment = bootloader.bytes;
    segment.resize(segment.len().next_multiple_of(4), ERASED);

    let header = CopyupHeader {
        load_addr: bootloader.base,
        size: segment.len() as u32,
        vector_table_offset: bootloader.vector_table - bootloader.base,
    };

    let mut partition = copyup.bytes;
    partition.resize(COPYUP_SIZE, ERASED);
    partition.extend_from_slice(&header.to_bytes());
    partition.extend_from_slice(&segment);

    println!(
        "bootloader segment: load {:#010x}, {} bytes, vector table +{:#x}",
        header.load_addr, header.size, header.vector_table_offset
    );
    Ok(partition)
}

fn assemble_image(mut partition: Vec<u8>, application: &[u8]) -> Result<Vec<u8>, String> {
    bootutil::validate(application)?;
    partition.resize(PARTITION_SIZE, ERASED);
    partition.extend_from_slice(application);
    Ok(partition)
}
