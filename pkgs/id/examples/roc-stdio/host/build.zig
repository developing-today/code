//! Build script for the native `roc-stdio` host shim (`libhost.a`).
//!
//! ABI contract (`../platform.roc`, `targets.x64musl` and `targets.arm64musl`; `../../roc-world/ABI.md`):
//! compiles `src/stdio_host.zig` as a static Linux musl archive linked
//! into native stdio executables (distinct from the wasm32 `plaza_*` ABI).

const std = @import("std");

pub fn build(b: *std.Build) void {
    const Optimize = if (@hasDecl(std.builtin, "OptimizeMode"))
        std.builtin.OptimizeMode
    else
        std.lang.Optimize;
    const release_small: Optimize = std.meta.stringToEnum(Optimize, "ReleaseSmall") orelse
        std.meta.stringToEnum(Optimize, "small").?;
    const optimize = b.standardOptimizeOption(.{ .preferred_optimize_mode = release_small });
    const arm64 = b.option(bool, "arm64", "Build the arm64musl host instead of x64musl") orelse false;
    const target = b.resolveTargetQuery(.{
        .cpu_arch = if (arm64) .aarch64 else .x86_64,
        .os_tag = .linux,
        .abi = .musl,
    });
    const lib = b.addLibrary(.{
        .linkage = .static,
        .name = "host",
        .root_module = b.createModule(.{
            .root_source_file = b.path("src/stdio_host.zig"),
            .target = target,
            .optimize = optimize,
            .link_libc = true,
            .strip = !std.mem.eql(u8, @tagName(optimize), "Debug") and
                !std.mem.eql(u8, @tagName(optimize), "debug"),
            .pic = true,
        }),
    });
    const copy = b.addUpdateSourceFiles();
    const archive = if (arm64) "../targets/arm64musl/libhost.a" else "../targets/x64musl/libhost.a";
    copy.addCopyFileToSource(lib.getEmittedBin(), archive);
    b.getInstallStep().dependOn(&copy.step);
}
