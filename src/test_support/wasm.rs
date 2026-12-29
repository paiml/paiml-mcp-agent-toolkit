//! WASM modules, byte by byte.

/// Add `n` in the LEB128 form of WASM.
pub(crate) fn push_u32_leb(mut n: u32, out: &mut Vec<u8>) {
    loop {
        let mut byte = (n & 0x7f) as u8;
        n >>= 7;
        if n != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if n == 0 {
            break;
        }
    }
}

/// Add the section `id` with its length.
pub(crate) fn push_section(wasm: &mut Vec<u8>, id: u8, payload: &[u8]) {
    wasm.push(id);
    push_u32_leb(payload.len() as u32, wasm);
    wasm.extend_from_slice(payload);
}

pub(crate) fn simple_function_wasm() -> Vec<u8> {
    vec![
        0x00, 0x61, 0x73, 0x6d, // magic
        0x01, 0x00, 0x00, 0x00, // version
        // Type section
        0x01, 0x05, // section id 1, size 5
        0x01, // 1 type
        0x60, 0x00, 0x01, 0x7f, // func type: () -> i32
        // Function section
        0x03, 0x02, // section id 3, size 2
        0x01, 0x00, // 1 function, type 0
        // Code section
        0x0a, 0x09, // section id 10, size 9
        0x01, // 1 function body
        0x07, // body size 7
        0x00, // 0 locals
        0x41, 0x01, // i32.const 1
        0x41, 0x02, // i32.const 2
        0x6a, // i32.add
        0x0b, // end
    ]
}

/// A function with control flow, memory and arithmetic, and a memory of `min_pages` pages.
pub(crate) fn mixed_instructions_wasm(min_pages: u8) -> Vec<u8> {
    vec![
        0x00, 0x61, 0x73, 0x6d, // magic
        0x01, 0x00, 0x00, 0x00, // version
        // Type section
        0x01, 0x05, // section id 1, size 5
        0x01, // 1 type
        0x60, 0x00, 0x01, 0x7f, // func type: () -> i32
        // Function section
        0x03, 0x02, // section id 3, size 2
        0x01, 0x00, // 1 function, type 0
        // Memory section
        0x05, 0x03, // section id 5, size 3
        0x01, // 1 memory
        0x00, min_pages, // no max
        // Code section with mixed instructions
        0x0a, 0x11, // section id 10, size 17
        0x01, // 1 function body
        0x0f, // body size 15
        0x00, // 0 locals
        0x02, 0x7f, // block returning i32
        0x41, 0x00, // i32.const 0
        0x28, 0x02, 0x00, // i32.load
        0x41, 0x01, // i32.const 1
        0x6a, // i32.add
        0x0c, 0x00, // br 0
        0x0b, // end block
        0x0b, // end function
    ]
}
