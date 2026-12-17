// Fills a frame of palette indices, four to a word (WGSL has no u8 storage).

struct Params {
    words: u32,
    value: u32, // the index repeated in all four bytes
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> frame: array<u32>;

const WORKGROUP_SIZE: u32 = 64u;

@compute @workgroup_size(64)
fn clear(@builtin(global_invocation_id) id: vec3<u32>, @builtin(num_workgroups) groups: vec3<u32>) {
    // Dispatches past 65535 workgroups wrap into y
    let word = id.y * groups.x * WORKGROUP_SIZE + id.x;
    if word < params.words {
        frame[word] = params.value;
    }
}
