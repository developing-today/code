//! Build script for the native `roc-stdio` host shim (`libhost.a`).
//!
//! ABI contract (`../platform.roc`, `targets.x64musl`; `../../roc-world/ABI.md`):
//! compiles `src/stdio_host.zig` as a static `x86_64-linux-musl` archive linked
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
    const target = b.resolveTargetQuery(.{
        .cpu_arch = .x86_64,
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
    copy.addCopyFileToSource(lib.getEmittedBin(), "../targets/x64musl/libhost.a");
    b.getInstallStep().dependOn(&copy.step);
}
