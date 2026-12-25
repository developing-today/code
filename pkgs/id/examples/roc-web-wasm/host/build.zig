// Builds the freestanding import-free `wasm32` host object from `src/host.zig`
// for `../platform.roc` (invoked by `../build-host.sh`). Implements the
// `roc-web-wasm` ABI v1 specified in `../ABI.md` (linear `memory`, 14 `web_*`
// exports with `web_abi_version() -> 1`, and 6 internal Roc runtime hooks).
const std = @import("std");

pub fn build(b: *std.Build) void {
    const Optimize = if (@hasDecl(std.builtin, "OptimizeMode"))
        std.builtin.OptimizeMode
    else
        std.lang.Optimize;
    const release_small: Optimize = std.meta.stringToEnum(Optimize, "ReleaseSmall") orelse
        std.meta.stringToEnum(Optimize, "small").?;
    const optimize = b.standardOptimizeOption(.{ .preferred_optimize_mode = release_small });
    const target = b.resolveTargetQuery(.{ .cpu_arch = .wasm32, .os_tag = .freestanding, .abi = .none });
    const obj = b.addObject(.{
        .name = "host",
        .root_module = b.createModule(.{
            .root_source_file = b.path("src/host.zig"),
            .target = target,
            .optimize = optimize,
            .strip = !std.mem.eql(u8, @tagName(optimize), "Debug") and
                !std.mem.eql(u8, @tagName(optimize), "debug"),
            .pic = true,
        }),
    });
    obj.link_function_sections = true;
    obj.link_data_sections = true;
    obj.bundle_compiler_rt = true;
    const copy = b.addUpdateSourceFiles();
    copy.addCopyFileToSource(obj.getEmittedBin(), "../targets/wasm32/host.wasm");
    b.getInstallStep().dependOn(&copy.step);
}
