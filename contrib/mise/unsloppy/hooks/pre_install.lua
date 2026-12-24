local TARGETS = {
    ["darwin/arm64"] = { triple = "aarch64-apple-darwin", ext = "tar.gz" },
    ["darwin/amd64"] = { triple = "x86_64-apple-darwin", ext = "tar.gz" },
    ["linux/amd64"] = { triple = "x86_64-unknown-linux-gnu", ext = "tar.gz" },
    ["linux/arm64"] = { triple = "aarch64-unknown-linux-gnu", ext = "tar.gz" },
    ["windows/amd64"] = { triple = "x86_64-pc-windows-msvc", ext = "zip" },
}

function PLUGIN:PreInstall(ctx)
    local key = RUNTIME.osType .. "/" .. RUNTIME.archType
    local target = TARGETS[key]
    if target == nil then
        error("unsloppy has no prebuilt release archive for " .. key)
    end

    local tag = "v" .. ctx.version:gsub("^v", "")
    local archive = "unsloppy-" .. tag .. "-" .. target.triple .. "." .. target.ext
    local url = "https://github.com/MustCodeAl/unsloppy/releases/download/" .. tag .. "/" .. archive
    return {
        version = ctx.version,
        url = url,
    }
end
