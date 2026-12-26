//! Inline patches on the game's own code: each site jumps into a stub that calls this DLL around the site's copied
//! instructions — a pass on every step of the match loop, a paused or ended replay's included, and before the match cleanup's leave call, the repair and refund
//! counts, the frame time the trigger run takes, and the integrity state set behind every write of the count it is
//! checked against (`coexist`). Where the game looks its own code pages over, every check the layout names is shut
//! before the first jump goes in, so none reads a patch. A DLL that comes after the game remapped its image gets no
//! writable view of it: that view takes no protection change, the game keeps no handle of its section, and it ends
//! itself once the view is replaced. Such a game runs without the patches, and the install's log says so.

use std::ops::Range;

use crate::instruction::{
    argument_register, call_register, jump_bytes, relocatable_prefix, relocated_prefix, restore_state, save_state, trailing_call, JUMP_BYTES, LONGEST,
};

const MAX_PREFIX: usize = 2 * LONGEST;
const STUB_SLOT: usize = 0x100;

/// What a stub passes to its gates: a pass, or the first totals column a resource site adds to (0 repair, 2 refund).
const KIND_PASS: u32 = u32::MAX;
/// The site hands the trigger run its frame time in the accumulator, which the stub filters through a gate.
const KIND_TRIGGER_DELAY: u32 = u32::MAX - 1;
const KIND_REPAIR: u32 = 0;
const KIND_REFUND: u32 = 2;
/// An instruction that writes the count the integrity checkpoints derive their expected value from: the stub mends
/// the state right behind it.
const KIND_MEND: u32 = u32::MAX - 3;

/// `and eax, 0x3ff`: where a check of the game's code pages starts. The count it masks lets about one call in seven on.
const CHECK: [u8; JUMP_BYTES] = [0x25, 0xff, 0x03, 0x00, 0x00];
/// `or eax, 0x100`: what the code patches write over it. The count then never stands under the 0x92 the game compares it
/// with, so every check leaves through the game's own jump and reads no page.
const CHECK_SHUT: [u8; JUMP_BYTES] = [0x0d, 0x00, 0x01, 0x00, 0x00];
/// `rdtsc`, which stands behind it.
const CHECK_BEHIND: [u8; 2] = [0x0f, 0x31];
/// `cmp eax, 0x92; jae`, which stand ahead of it: the threshold tells a check of the code pages from the game's other
/// sampled checks, which share the `rdtsc` and the mask.
const CHECK_AHEAD: [u8; 7] = [0x3d, 0x92, 0x00, 0x00, 0x00, 0x0f, 0x83];

/// Whether `code`, from the `rdtsc` on, is a check: the instruction the patches replace, between that and the compare
/// and jump that leave it.
fn is_check(code: &[u8]) -> bool {
    code.strip_prefix(CHECK_BEHIND.as_slice()).and_then(|code| code.strip_prefix(CHECK.as_slice())).is_some_and(|code| code.starts_with(&CHECK_AHEAD))
}

/// mov ecx, eax
const ACCUMULATOR_ARGUMENT: [u8; 2] = [0x89, 0xc1];

struct Plan {
    address: usize,
    kind: u32,
    prefix: [u8; MAX_PREFIX],
    prefix_len: usize,
    /// The end of the copied instructions the gates surround: the `lead` ones and the site's own instruction after them.
    first: usize,
}

/// The patch of the site whose instruction stands `lead` bytes into `code`, the game's code at `address`: the run of whole
/// instructions from `address` through that one and on until the jump fits. `None` when `lead` is no instruction boundary,
/// or the run cannot move or reaches past a return or jump.
fn plan_at(address: usize, kind: u32, lead: usize, code: &[u8], wide: bool) -> Option<Plan> {
    if relocatable_prefix(code, wide, lead)? != lead {
        return None;
    }
    let first = relocatable_prefix(code, wide, lead + 1)?;
    let prefix_len = relocatable_prefix(code, wide, first.max(JUMP_BYTES))?;
    let mut plan = Plan { address, kind, prefix: [0; MAX_PREFIX], prefix_len, first };
    plan.prefix[..prefix_len].copy_from_slice(&code[..prefix_len]);
    Some(plan)
}

/// Assembles the stub of one site, placed at `stub`: full state save, `before(kind)`, restore, the copied instructions
/// through the site's own, state save, `after(kind)`, restore, the rest of the copied instructions, and the jump back to
/// `address + prefix_len`. A gate left out leaves out its save and restore too.
/// A return inside the rest ends the stub the way it ended the site; the jump back stays behind it, unreached. A call that
/// closes the copied instructions is entered as [`emit_filter`] enters its call, so the callee returns into the game.
fn emit_stub(stub: usize, plan: &Plan, before: Option<usize>, after: Option<usize>, wide: bool, out: &mut Vec<u8>) -> Option<()> {
    let surround = |out: &mut Vec<u8>, target: usize| {
        out.extend(save_state(wide));
        out.extend(argument_register(plan.kind));
        out.extend(call_register(target, wide));
        out.extend(restore_state(wide));
    };
    let first = plan.first;
    let call = trailing_call(&plan.prefix[..plan.prefix_len], wide);
    if let Some(before) = before {
        surround(out, before);
    }
    copy(stub, plan, 0..first, wide, out)?;
    if let Some(after) = after {
        surround(out, after);
    }
    match call {
        Some(call) => {
            copy(stub, plan, first..call, wide, out)?;
            enter_call(stub, plan, call, wide, out)
        }
        None => {
            copy(stub, plan, first..plan.prefix_len, wide, out)?;
            jump_back(stub, plan, out)
        }
    }
}

/// Assembles the stub of a site that sets up a `call` the game makes and leaves the called run's frame-time value in the
/// accumulator: the site's own setup runs (byte for byte, so a thread stopped between those instructions lands at the same
/// offset here), `gate(value)` replaces the value, and the stub tail-jumps into the call with the game's own return
/// address pushed. The called run returns into the game past the call, never into the stub, so no return address of the
/// game's points inside the unwind-less stub region.
fn emit_filter(stub: usize, plan: &Plan, gate: usize, wide: bool, out: &mut Vec<u8>) -> Option<()> {
    let call = plan.prefix_len.checked_sub(JUMP_BYTES)?;
    if plan.prefix.get(call) != Some(&0xe8) {
        return None;
    }
    copy(stub, plan, 0..call, wide, out)?;
    if wide {
        // The setup left the value in ecx; gate(ecx) answers in eax, which becomes the call's ecx again.
        out.extend(call_register(gate, true));
        out.extend_from_slice(&ACCUMULATOR_ARGUMENT);
    } else {
        // The setup pushed the value and left it in eax; gate(eax) answers in eax, which overwrites the pushed value.
        out.extend_from_slice(&ACCUMULATOR_ARGUMENT);
        out.extend(call_register(gate, false));
        out.extend_from_slice(&[0x89, 0x04, 0x24]); // mov [esp], eax
    }
    enter_call(stub, plan, call, wide, out)
}

/// Enters the site's closing `call` at `call` the way the site does, its return address pushed and a jump into the
/// callee: on x64 the callee's frame then unwinds into the game function, not into the stub region's leaf entry.
fn enter_call(stub: usize, plan: &Plan, call: usize, wide: bool, out: &mut Vec<u8>) -> Option<()> {
    let end = plan.address + plan.prefix_len;
    push_address(end, wide, out);
    let relative = i32::from_le_bytes(plan.prefix[call + 1..call + JUMP_BYTES].try_into().ok()?);
    let target = end.wrapping_add(relative as usize);
    let jump_at = stub + out.len();
    out.extend_from_slice(&jump_bytes(jump_at, target)?);
    Some(())
}

/// Pushes the absolute address without touching a register: `push imm32`, and on x64 the high half written over the sign extension.
fn push_address(address: usize, wide: bool, out: &mut Vec<u8>) {
    out.push(0x68); // push imm32
    out.extend_from_slice(&(address as u32).to_le_bytes());
    if wide {
        out.extend_from_slice(&[0xc7, 0x44, 0x24, 0x04]); // mov dword [rsp+4], imm32
        out.extend_from_slice(&((address as u64 >> 32) as u32).to_le_bytes());
    }
}

fn copy(stub: usize, plan: &Plan, range: Range<usize>, wide: bool, out: &mut Vec<u8>) -> Option<()> {
    let placement = stub + out.len();
    let start = out.len();
    out.resize(start + range.len(), 0);
    relocated_prefix(&plan.prefix[range.clone()], wide, range.len(), plan.address + range.start, placement, &mut out[start..])?;
    Some(())
}

fn jump_back(stub: usize, plan: &Plan, out: &mut Vec<u8>) -> Option<()> {
    let jump_at = stub + out.len();
    out.extend_from_slice(&jump_bytes(jump_at, plan.address + plan.prefix_len)?);
    Some(())
}

mod imp {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering::{Acquire, Release};
    use std::sync::{Mutex, OnceLock};

    use bwrapi_layout::{IntegrityLayout, Layout, ResourceWrite};
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{VirtualFree, VirtualProtect, MEM_RELEASE, PAGE_EXECUTE_READ};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use super::{
        emit_filter, emit_stub, is_check, plan_at, Plan, CHECK, CHECK_BEHIND, CHECK_SHUT, KIND_MEND, KIND_PASS, KIND_REFUND, KIND_REPAIR,
        KIND_TRIGGER_DELAY, STUB_SLOT,
    };
    use crate::detour::{alloc_region, code_at, Refusal};
    use crate::instruction::{jump_bytes, JUMP_BYTES, WIDE};
    use crate::{boot, resources};

    static ACTIVE: AtomicBool = AtomicBool::new(false);
    /// The module and the integrity cells the mend stubs set the state from.
    static MENDED: OnceLock<(usize, IntegrityLayout)> = OnceLock::new();

    /// A detour's entry jump that stands in the game's code, with the entry's own bytes: [`withdraw`] puts them back.
    #[derive(Clone, Copy)]
    struct Standing {
        address: usize,
        write: usize,
        original: [u8; JUMP_BYTES],
    }

    /// The detour entries that stand in the game's code, for [`withdraw`].
    static STANDING: Mutex<Vec<Standing>> = Mutex::new(Vec::new());

    /// Whether the game's code carries the hooks: `resources` then leaves its pages writable.
    pub(crate) fn active() -> bool {
        ACTIVE.load(Acquire)
    }

    /// Patches every site the layout names, or none of them. Whatever came of it, the section watch has served its purpose.
    pub(crate) fn install(module: usize, layout: &Layout) {
        // A build whose checks the layout does not meet keeps the page-fault path: they would end the game once the code
        // carries patches.
        if crate::coexist::traced(&layout.integrity) || !layout.code_sites.page_checks.is_empty() {
            if let Err(reason) = unsafe { patch_all(module, layout) } {
                crate::bwapi::log(&format!("code patches: not installed, {reason}"));
            }
        } else {
            crate::bwapi::log("code patches: not installed, the layout meets neither the integrity checkpoints nor the page checks of this build");
        }
        crate::sections::stop();
    }

    unsafe fn patch_all(module: usize, layout: &Layout) -> Result<(), String> {
        if boot::ALIAS_BASE.load(Acquire) == 0 {
            let alias = crate::sections::map_alias(module, layout)
                .map_err(|reason| format!("no writable view of the game's image ({reason}; {})", crate::sections::describe()))?;
            boot::ALIAS_BASE.store(alias, Release);
        }
        let (sites, writes) = (layout.code_sites, layout.resource_writes);
        // Every check is told from its bytes before anything is written: a copy left as it is would read the patches.
        for &check in sites.page_checks {
            match unsafe { code_at(module + check - CHECK_BEHIND.len()) } {
                Some(code) if is_check(code) => {}
                Some(code) => {
                    return Err(format!(
                        "the page check at module+{:#x} is not the instruction the layout names: behind it stand {:02x?}",
                        check,
                        &code[..code.len().min(16)]
                    ));
                }
                None => return Err(format!("the page check at module+{:#x} is not readable", check)),
            }
        }
        // The count's writes come first: from the first jump on, the state must stand at what the checkpoints expect.
        let wanted = layout
            .integrity
            .expected_writes
            .iter()
            .map(|&write| (write, KIND_MEND))
            .chain(
                [(sites.step, KIND_PASS), (sites.leave, KIND_PASS), (sites.trigger_delay, KIND_TRIGGER_DELAY)]
                    .into_iter()
                    .map(|(rva, kind)| (ResourceWrite { at: rva, lead: 0 }, kind)),
            )
            .chain(writes.repairs.iter().map(|&write| (write, KIND_REPAIR)))
            .chain(writes.refunds.iter().map(|&write| (write, KIND_REFUND)))
            .collect::<Vec<(ResourceWrite, u32)>>();
        let plans = wanted
            .iter()
            .map(|&(write, kind)| {
                let address = module + write.at - write.lead;
                plan(address, write.lead, kind).ok_or_else(|| match unsafe { code_at(address) } {
                    Some(code) => format!(
                        "the site at module+{:#x} (kind {kind:#x}) cannot be patched: its bytes are {:02x?}",
                        write.at - write.lead,
                        &code[..code.len().min(16)]
                    ),
                    None => format!("the site at module+{:#x} (kind {kind:#x}) is not readable", write.at - write.lead),
                })
            })
            .collect::<Result<Vec<Plan>, String>>()?;
        let reach: Vec<(usize, usize)> = plans.iter().map(|plan| (plan.address, plan.address + plan.prefix_len)).collect();
        let region = alloc_region(module, plans.len() * STUB_SLOT + table_bytes(plans.len()), &reach);
        if region == 0 {
            return Err(format!("no memory for the stubs within reach of the {} sites", plans.len()));
        }
        if !place_stubs(region, &plans) {
            release_region(region);
            return Err("the stubs could not be placed".to_owned());
        }
        // This runs on the game thread, the one that raises the count, so the state stays right until the stubs take over.
        let _ = MENDED.set((module, layout.integrity));
        crate::coexist::mend(module, &layout.integrity);
        // The checks shut before the first jump goes in: from that jump on, none of them reads a patch.
        if let Err(reason) = unsafe { shut_checks(module, sites.page_checks) } {
            unname_the_region(region, plans.len());
            release_region(region);
            return Err(reason);
        }
        let mut refusal = None;
        let failed = plans.iter().enumerate().position(|(index, plan)| match unsafe { patch_site(module, region, index, plan) } {
            Ok(()) => false,
            Err(refused) => {
                refusal = Some(refused);
                true
            }
        });
        let Some(failed) = failed else {
            ACTIVE.store(true, Release);
            return Ok(());
        };
        let restored = plans[..failed].iter().position(|plan| restore_site(module, plan).is_err()).unwrap_or(failed);
        let write = refusal.map_or_else(|| "its jump cannot reach the stub".to_owned(), |refusal| refusal.to_string());
        let mut reason = format!("site {failed} of {} could not be written ({write})", plans.len());
        reason.push_str(&format!("; {restored} of the sites already written were put back"));
        if restored == failed {
            // No patch stands, so the checks may run again; one that stays shut reads no patch either way.
            let stuck = unsafe { open_checks(module, sites.page_checks) };
            unname_the_region(region, plans.len());
            release_region(region);
            if stuck > 0 {
                reason.push_str(&format!("; {stuck} page checks stay shut"));
            }
        } else {
            // A site that kept its jump still runs its stub: the code carries hooks, so the stubs do the counting and
            // the integrity mending runs, and the page-fault path stays off, which would count those writes again. The
            // checks stay shut with it.
            ACTIVE.store(true, Release);
        }
        Err(reason)
    }

    fn plan(address: usize, lead: usize, kind: u32) -> Option<Plan> {
        plan_at(address, kind, lead, unsafe { code_at(address) }?, WIDE)
    }

    /// Writes the stubs and, on x64, the function table of the region, turns it executable and, last, names it: a
    /// failure leaves nothing named.
    unsafe fn place_stubs(region: usize, plans: &[Plan]) -> bool {
        let (before, after) = (before as *const () as usize, after as *const () as usize);
        for (index, plan) in plans.iter().enumerate() {
            let stub = region + index * STUB_SLOT;
            let mut code = Vec::with_capacity(STUB_SLOT);
            let emitted = match plan.kind {
                KIND_TRIGGER_DELAY => emit_filter(stub, plan, trigger_delay as *const () as usize, WIDE, &mut code),
                KIND_PASS => emit_stub(stub, plan, Some(before), None, WIDE, &mut code),
                KIND_MEND => emit_stub(stub, plan, None, Some(mend as *const () as usize), WIDE, &mut code),
                _ => emit_stub(stub, plan, Some(before), Some(after), WIDE, &mut code),
            };
            if emitted.is_none() {
                return false;
            }
            std::ptr::copy_nonoverlapping(code.as_ptr(), stub as *mut u8, code.len());
        }
        if WIDE {
            write_table(region, plans.len());
        }
        let mut previous = 0;
        let span = plans.len() * STUB_SLOT + table_bytes(plans.len());
        if VirtualProtect(region as _, span, PAGE_EXECUTE_READ, &mut previous) == 0 {
            return false;
        }
        FlushInstructionCache(GetCurrentProcess(), region as _, span);
        !WIDE || unsafe { name_the_region(region, plans.len()) }
    }

    fn release_region(region: usize) {
        unsafe { VirtualFree(region as _, 0, MEM_RELEASE) };
    }

    #[repr(C)]
    struct RuntimeFunction {
        begin: u32,
        end: u32,
        unwind: u32,
    }

    /// UNWIND_INFO: version 1 in the low three bits and no flags, no prologue, no unwind codes.
    const LEAF_UNWIND_INFO: [u8; 4] = [1, 0, 0, 0];

    /// x86 code unwinds by its frames: only x64 names the region.
    fn table_bytes(stubs: usize) -> usize {
        if WIDE {
            stubs * std::mem::size_of::<RuntimeFunction>() + LEAF_UNWIND_INFO.len()
        } else {
            0
        }
    }

    /// The stub region joins the runtime's function lookup under `RtlAddFunctionTable`, so nothing that walks the stack
    /// of a hooked call sees unnamed memory: one entry per stub slot, each naming the same unwind info. It carries no
    /// unwind codes, for the stubs join their sites with jumps and an exception inside one cannot unwind through it either way.
    unsafe fn name_the_region(region: usize, stubs: usize) -> bool {
        let Some(add) = bwrapi_client::system::procedure("ntdll.dll", b"RtlAddFunctionTable\0") else {
            return false;
        };
        type AddFunctionTable = unsafe extern "system" fn(*const RuntimeFunction, u32, u64) -> u8;
        let add: AddFunctionTable = unsafe { std::mem::transmute(add) };
        unsafe { add((region + stubs * STUB_SLOT) as *const RuntimeFunction, stubs as u32, region as u64) != 0 }
    }

    /// Takes the region out of the function lookup before it is freed; x86 never named it and has no such call.
    fn unname_the_region(region: usize, stubs: usize) {
        let Some(delete) = bwrapi_client::system::procedure("ntdll.dll", b"RtlDeleteFunctionTable\0") else {
            return;
        };
        type DeleteFunctionTable = unsafe extern "system" fn(*const RuntimeFunction) -> u8;
        let delete: DeleteFunctionTable = unsafe { std::mem::transmute(delete) };
        unsafe { delete((region + stubs * STUB_SLOT) as *const RuntimeFunction) };
    }

    unsafe fn write_table(region: usize, stubs: usize) {
        let at = region + stubs * STUB_SLOT;
        let info = stubs * std::mem::size_of::<RuntimeFunction>();
        for index in 0..stubs {
            let entry = at + index * std::mem::size_of::<RuntimeFunction>();
            unsafe {
                std::ptr::write(
                    entry as *mut RuntimeFunction,
                    RuntimeFunction {
                        begin: (index * STUB_SLOT) as u32,
                        end: ((index + 1) * STUB_SLOT) as u32,
                        unwind: (stubs * STUB_SLOT + info) as u32,
                    },
                );
            }
        }
        unsafe { std::ptr::copy_nonoverlapping(LEAF_UNWIND_INFO.as_ptr(), (at + info) as *mut u8, LEAF_UNWIND_INFO.len()) };
    }

    /// Writes the site's jump over the site's first bytes.
    unsafe fn patch_site(module: usize, region: usize, index: usize, plan: &Plan) -> Result<(), Refusal> {
        let stub = region + index * STUB_SLOT;
        let jump = jump_bytes(plan.address, stub).ok_or(Refusal::Entry)?;
        unsafe { write_code(plan.address, boot::writable(plan.address, module), &jump, |at| lands(plan, stub, at)) }
    }

    /// Where a thread stopped at `at`, inside the instructions the site's jump covers, resumes in its stub. A filter
    /// stub mirrors the site's setup bytes at its own entry, so such a thread resumes at the matching offset and repeats
    /// none of them. The other stubs instead restart their covered instructions from the top; a thread can only be
    /// stopped inside one of those sites if another thread is part way through it, and they are instructions of the
    /// game's match loop and cleanup, which the one thread this patch runs on also runs — so no other thread is ever
    /// inside them.
    fn lands(plan: &Plan, stub: usize, at: usize) -> Option<usize> {
        (at > plan.address && at < plan.address + plan.prefix_len).then(|| stub + if plan.kind == KIND_TRIGGER_DELAY { at - plan.address } else { 0 })
    }

    /// Writes five bytes over the code at `address` with every other thread stopped, a thread that stands inside the
    /// replaced instructions moved to where `land` says before any runs on. The write goes through `write`, the writable
    /// copy of `address`.
    unsafe fn write_code(address: usize, write: usize, bytes: &[u8; JUMP_BYTES], land: impl Fn(usize) -> Option<usize>) -> Result<(), Refusal> {
        let landed = crate::detour::while_others_stopped(
            |context| land(crate::detour::instruction(context)),
            || {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), write as *mut u8, bytes.len());
                true
            },
        );
        if landed.is_ok() {
            FlushInstructionCache(GetCurrentProcess(), address as _, JUMP_BYTES);
        }
        landed
    }

    /// Writes a detour's entry jump at `address`, through `write`: one stopped inside the covered bytes resumes at the
    /// same offset in `trampoline`, which runs them. Refused when the other threads could not be stopped for the write.
    pub(crate) unsafe fn stand(address: usize, write: usize, jump: [u8; JUMP_BYTES], trampoline: usize, covered: usize) -> Result<(), Refusal> {
        let original = std::ptr::read_volatile(address as *const [u8; JUMP_BYTES]);
        let mut standing = crate::lock(&STANDING);
        let landed = unsafe { write_code(address, write, &jump, |at| (at > address && at < address + covered).then(|| trampoline + (at - address))) };
        if landed.is_ok() {
            standing.push(Standing { address, write, original });
        }
        landed
    }

    /// Puts the entry's own bytes back at `address`, where [`stand`] wrote a jump; false when the other threads could not
    /// be stopped for it, and the jump stands on.
    pub(crate) unsafe fn withdraw(address: usize) -> bool {
        let mut standing = crate::lock(&STANDING);
        let Some(index) = standing.iter().position(|site| site.address == address) else {
            return false;
        };
        let site = standing[index];
        let landed = unsafe { write_code(site.address, site.write, &site.original, |_| None) }.is_ok();
        if landed {
            standing.remove(index);
        }
        landed
    }

    /// Puts the site's first bytes back with every other thread stopped: one standing inside them resumes at the site,
    /// whose instructions are whole again by then.
    unsafe fn restore_site(module: usize, plan: &Plan) -> Result<(), Refusal> {
        let site = plan.address;
        let first: [u8; JUMP_BYTES] = plan.prefix[..JUMP_BYTES].try_into().expect("a site's prefix covers its jump");
        unsafe { write_code(site, boot::writable(site, module), &first, |at| (at > site && at < site + plan.prefix_len).then_some(site)) }
    }

    /// Shuts the page checks one after the other; a check that takes no write ends it, and the checks shut before it are
    /// opened again as far as the same write goes.
    pub(super) unsafe fn shut_checks(module: usize, checks: &[usize]) -> Result<(), String> {
        for (shut, &check) in checks.iter().enumerate() {
            if let Err(refusal) = unsafe { write_code(module + check, boot::writable(module + check, module), &CHECK_SHUT, |_| None) } {
                let stuck = shut - unsafe { write_checks(module, &checks[..shut], &CHECK) };
                return Err(format!(
                    "the page check at module+{:#x} could not be shut ({refusal}){}",
                    check,
                    if stuck == 0 { "" } else { "; the checks before it stay shut" }
                ));
            }
        }
        Ok(())
    }

    /// Opens the checks again and answers the ones that stay shut: with no patch standing there is none for them to read.
    pub(super) unsafe fn open_checks(module: usize, checks: &[usize]) -> usize {
        checks.len() - unsafe { write_checks(module, checks, &CHECK) }
    }

    /// Writes `bytes` over check after check and answers how many took it: the first that takes no write ends it.
    unsafe fn write_checks(module: usize, checks: &[usize], bytes: &[u8; JUMP_BYTES]) -> usize {
        checks
            .iter()
            .take_while(|&&check| unsafe { write_code(module + check, boot::writable(module + check, module), bytes, |_| None) }.is_ok())
            .count()
    }

    // A panic must not unwind into the game's frames: the gates stop it here.
    member_fn! {
        unsafe fn before(kind: u32) {
            let _ = catch_unwind(|| {
                if kind == KIND_PASS {
                    crate::hook::frame_step();
                } else {
                    resources::economy_before(kind as usize);
                }
            });
        }
    }

    member_fn! {
        unsafe fn after(kind: u32) {
            let _ = catch_unwind(|| resources::economy_after(kind as usize));
        }
    }

    member_fn! {
        unsafe fn mend(_kind: u32) {
            if let Some((module, integrity)) = MENDED.get() {
                let _ = catch_unwind(|| crate::coexist::mend(*module, integrity));
            }
        }
    }

    member_fn! {
        unsafe fn trigger_delay(ms: u32) -> u32 {
            catch_unwind(AssertUnwindSafe(|| {
                crate::hook::game_state().map_or(ms, |(memory, layout)| crate::commands::trigger_delay(memory, layout, ms))
            }))
            .unwrap_or(ms)
        }
    }
}

pub(crate) use imp::{active, install, stand, withdraw};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruction::{relocatable_length, JUMP_BYTES};

    fn plan(address: usize, kind: u32, prefix: &[u8]) -> Plan {
        let mut copy = [0; MAX_PREFIX];
        copy[..prefix.len()].copy_from_slice(prefix);
        let first = relocatable_length(prefix, true).unwrap();
        Plan { address, kind, prefix: copy, prefix_len: prefix.len(), first }
    }

    #[test]
    fn a_site_ending_its_function_is_planned_from_its_lead() {
        // sar eax, 2; add [rcx+0x30], eax; ret; and the next function, mov eax, 0x1234; ret.
        let code = [0xc1, 0xf8, 0x02, 0x01, 0x41, 0x30, 0xc3, 0xb8, 0x34, 0x12, 0x00, 0x00, 0xc3];
        for wide in [false, true] {
            assert!(plan_at(0x1003, 2, 0, &code[3..], wide).is_none());
            assert!(plan_at(0x1000, 2, 2, &code, wide).is_none());
            let site = plan_at(0x1000, 2, 3, &code, wide).unwrap();
            assert_eq!((site.first, site.prefix_len), (6, 6));
        }
        let site = plan_at(0x1000, KIND_PASS, 0, &[0x88, 0x44, 0x0a, 0x01, 0xe8, 0x2e, 0x29, 0xf3, 0xff], true).unwrap();
        assert_eq!((site.first, site.prefix_len), (4, 9));
    }

    fn surround(kind: u32, target: usize, wide: bool) -> Vec<u8> {
        let mut code = save_state(wide);
        code.extend(argument_register(kind));
        code.extend(call_register(target, wide));
        code.extend(restore_state(wide));
        code
    }

    #[test]
    fn stubs_fit_their_slots() {
        for wide in [false, true] {
            for prefix in [&[0xa4; MAX_PREFIX][..], &[0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a]] {
                let resource = plan(0x7ff6_1000, 2, prefix);
                let mut stub = Vec::new();
                emit_stub(0x7ff6_0000, &resource, Some(0x7ff0_0000), Some(0x7ff0_0100), wide, &mut stub).unwrap();
                assert!(stub.len() <= STUB_SLOT, "{:?}", (stub.len(), STUB_SLOT));
            }
        }
    }

    #[test]
    fn the_stub_copies_the_instructions_and_returns_past_them() {
        let prefix = &[0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a][..];
        let site = plan(0x7ff6_1000, 2, prefix);
        let stub_at = 0x7ff6_0000usize;
        let mut stub = Vec::new();
        emit_stub(stub_at, &site, Some(0x7ff0_0000), Some(0x7ff0_0100), true, &mut stub).unwrap();
        let end = stub.len();
        assert_eq!(stub[end - 5], 0xe9);
        let rel = i32::from_le_bytes(stub[end - 4..].try_into().unwrap());
        assert_eq!(stub_at as isize + end as isize + rel as isize, (site.address + site.prefix_len) as isize);
        let surround = surround(site.kind, 0, true).len();
        assert_eq!(&stub[surround..surround + 2], &[0x89, 0x0a]);
        assert_eq!(&stub[surround + 2 + surround..surround + 2 + surround + 4], &[0x89, 0x0a, 0x89, 0x0a]);
    }

    #[test]
    fn a_return_inside_the_rest_ends_the_stub_after_the_gates() {
        let prefix = &[0x01, 0x41, 0x30, 0xc3][..];
        let site = plan(0x7ff6_1000, 2, prefix);
        let mut stub = Vec::new();
        emit_stub(0x7ff6_0000, &site, Some(0x7ff0_0000), Some(0x7ff0_0100), false, &mut stub).unwrap();
        let surround = surround(site.kind, 0, false).len();
        assert_eq!(&stub[surround..surround + 3], &[0x01, 0x41, 0x30]);
        assert_eq!(stub[surround + 3 + surround], 0xc3);
        assert_eq!(stub.len(), surround + 3 + surround + 1 + JUMP_BYTES);
    }

    #[test]
    fn the_surrounds_call_the_gates_with_the_kind() {
        let site = plan(0x7ff6_1000, 2, &[0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a]);
        let (before, after) = (0x7ff0_0000usize, 0x7ff0_0100usize);
        let mut stub = Vec::new();
        emit_stub(0x7ff6_0000, &site, Some(before), Some(after), true, &mut stub).unwrap();
        let first = surround(site.kind, before, true);
        assert_eq!(&stub[..first.len()], &first[..]);
        let second = surround(site.kind, after, true);
        assert_eq!(&stub[first.len() + 2..first.len() + 2 + second.len()], &second[..]);
    }

    #[test]
    fn a_check_is_the_masked_count_between_its_rdtsc_and_its_way_out() {
        let check: Vec<u8> = [&CHECK_BEHIND[..], &CHECK[..], &CHECK_AHEAD[..]].concat();
        assert!(is_check(&check));
        assert!(is_check(&[check.as_slice(), &[0x90][..]].concat()));
        assert!(!is_check(&check[..check.len() - 1]));
        for at in 0..check.len() {
            let mut other = check.clone();
            other[at] ^= 1;
            assert!(!is_check(&other), "{at}");
        }
    }

    /// Shuts a synthetic check the way the code patches shut the game's and runs it: past the masked count's jump stands
    /// the check itself, which a shut check never reaches and an open one does.
    #[cfg(all(test, windows))]
    #[test]
    fn a_shut_check_never_reaches_the_check() {
        use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
        use windows_sys::Win32::System::Memory::{VirtualAlloc, VirtualFree, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        unsafe {
            let region = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
            assert_ne!(region, 0);
            // rdtsc; and eax, 0x3ff; cmp eax, 0x92; jae past; mov eax, 0x600d; ret; past: ret.
            let function: Vec<u8> =
                [&CHECK_BEHIND[..], &CHECK[..], &CHECK_AHEAD[..], &[0x06, 0, 0, 0][..], &[0xb8, 0x0d, 0x60, 0, 0, 0xc3][..], &[0xc3][..]].concat();
            std::ptr::copy_nonoverlapping(function.as_ptr(), region as *mut u8, function.len());
            FlushInstructionCache(GetCurrentProcess(), region as _, function.len());
            let run: extern "C" fn() -> u32 = std::mem::transmute(region);
            let check = region + CHECK_BEHIND.len();
            let shut: Vec<u8> = [&CHECK_BEHIND[..], &CHECK_SHUT[..], &CHECK_AHEAD[..]].concat();
            let shown = || std::slice::from_raw_parts(region as *const u8, 14);
            let reached = || (0..0x1000).map(|_| run()).filter(|value| *value == 0x600d).count();
            assert!(reached() > 0, "an open check reaches the check");
            assert_eq!(super::imp::shut_checks(0, &[check]), Ok(()));
            assert_eq!(shown(), shut.as_slice());
            assert!((0..0x1000).map(|_| run()).all(|value| value != 0x600d && value >= 0x100));
            assert_eq!(super::imp::open_checks(0, &[check]), 0);
            assert_eq!(shown(), &function[..14]);
            assert!(reached() > 0, "an opened check reaches the check again");
            VirtualFree(region as _, 0, MEM_RELEASE);
        }
    }

    #[test]
    fn a_pass_stub_runs_no_after() {
        let prefix = &[0x89, 0x0a, 0x89, 0x0a, 0x89, 0x0a][..];
        let mut with = Vec::new();
        emit_stub(0x1000, &plan(0x2000, KIND_PASS, prefix), Some(0x900), Some(0x950), false, &mut with).unwrap();
        let mut without = Vec::new();
        emit_stub(0x1000, &plan(0x2000, KIND_PASS, prefix), Some(0x900), None, false, &mut without).unwrap();
        assert_eq!(with.len() - without.len(), surround(KIND_PASS, 0, false).len());
    }

    #[test]
    fn the_filter_mirrors_the_setup_then_tail_jumps_into_the_call() {
        for (wide, prefix, mirror) in
            [(true, &[0x8b, 0xc8, 0xe8, 0xf8, 0x1e, 0x10, 0x00][..], &[0x8b, 0xc8][..]), (false, &[0x50, 0xe8, 0xf2, 0xef, 0x0c, 0x00], &[0x50])]
        {
            let site = plan(0x40_0000, KIND_TRIGGER_DELAY, prefix);
            let (stub_at, gate) = (0x41_0000usize, 0x50_0000usize);
            let mut stub = Vec::new();
            emit_filter(stub_at, &site, gate, wide, &mut stub).unwrap();
            assert!(stub.len() <= STUB_SLOT, "{:?}", (stub.len(), STUB_SLOT));
            // The site's own setup comes first, byte for byte, so a thread stopped between its instructions lands here unchanged.
            assert_eq!(&stub[..mirror.len()], mirror);
            // The stub ends in a jump into the call, not a call: the game's trigger run returns into the game, never into the stub.
            let end = stub.len();
            assert_eq!(stub[end - JUMP_BYTES], 0xe9);
            let call = site.prefix_len - JUMP_BYTES;
            let trigger =
                (site.address + site.prefix_len).wrapping_add(i32::from_le_bytes(prefix[call + 1..call + JUMP_BYTES].try_into().unwrap()) as usize);
            assert_eq!((stub_at + end).wrapping_add(i32::from_le_bytes(stub[end - 4..].try_into().unwrap()) as usize), trigger);
            // The instruction past the site's own call is pushed as the return address right before the jump.
            assert_pushes_the_return(&stub[..end - JUMP_BYTES], site.address + site.prefix_len, wide);
        }
    }

    /// The code ends pushing `ret` with no register touched: `push imm32`, then on x64 the high half over the sign extension.
    fn assert_pushes_the_return(code: &[u8], ret: usize, wide: bool) {
        let ret = ret as u64;
        if wide {
            let tail = &code[code.len() - 13..];
            assert_eq!(tail[0], 0x68);
            assert_eq!(u32::from_le_bytes(tail[1..5].try_into().unwrap()), ret as u32);
            assert_eq!(&tail[5..9], &[0xc7, 0x44, 0x24, 0x04]);
            assert_eq!(u32::from_le_bytes(tail[9..13].try_into().unwrap()), (ret >> 32) as u32);
        } else {
            let tail = &code[code.len() - 5..];
            assert_eq!(tail[0], 0x68);
            assert_eq!(u32::from_le_bytes(tail[1..].try_into().unwrap()) as u64, ret);
        }
    }

    #[test]
    fn a_closing_call_is_entered_with_the_games_return_address() {
        // mov [rdx+rcx+1], al; call rel32.
        let prefix = &[0x88, 0x44, 0x0a, 0x01, 0xe8, 0x2e, 0x29, 0xf3, 0xff][..];
        let site = plan(0x7ff6_1000, KIND_PASS, prefix);
        let stub_at = 0x7ff6_0000usize;
        let mut stub = Vec::new();
        emit_stub(stub_at, &site, Some(0x7ff0_0000), None, true, &mut stub).unwrap();
        assert!(stub.len() <= STUB_SLOT);
        let surround = surround(KIND_PASS, 0, true).len();
        assert_eq!(&stub[surround..surround + 4], &prefix[..4]);
        let end = stub.len();
        assert_eq!(stub[end - JUMP_BYTES], 0xe9);
        let callee = (site.address + site.prefix_len).wrapping_add(i32::from_le_bytes(prefix[5..9].try_into().unwrap()) as usize);
        assert_eq!((stub_at + end).wrapping_add(i32::from_le_bytes(stub[end - 4..].try_into().unwrap()) as usize), callee);
        assert_pushes_the_return(&stub[..end - JUMP_BYTES], site.address + site.prefix_len, true);
        assert_eq!(end, surround + 4 + 13 + JUMP_BYTES);
    }

    /// Builds a filter stub around a synthetic site whose call targets a gate-filtered return value, runs it, and reads
    /// the value the trigger saw back out: a balanced stack and the right register carry it from the game's accumulator,
    /// through the gate, into the call, and back to the game's return address.
    #[cfg(all(test, windows))]
    #[test]
    fn a_filter_stub_filters_the_value_and_returns_through_the_games_address() {
        use crate::instruction::WIDE;
        use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
        use windows_sys::Win32::System::Memory::{
            VirtualAlloc, VirtualFree, VirtualProtect, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        unsafe {
            let region = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
            assert_ne!(region, 0);
            let put = |off: usize, bytes: &[u8]| std::ptr::copy_nonoverlapping(bytes.as_ptr(), (region + off) as *mut u8, bytes.len());
            // gate: eax = ecx + 1000; ret -- the gate reads its argument in ecx, as the stub leaves it.
            let gate = region;
            put(0, &[0x8d, 0x81, 0xe8, 0x03, 0x00, 0x00, 0xc3]);
            // trigger: returns the value the stub handed the call, so the test can read what it saw.
            let trigger = region + 0x020;
            put(0x020, if WIDE { &[0x89, 0xc8, 0xc3][..] } else { &[0x8b, 0x44, 0x24, 0x04, 0xc3] });
            // after: the game's own instruction past the call, where the trigger returns.
            let after = region + 0x040;
            put(0x040, if WIDE { &[0xc3][..] } else { &[0x83, 0xc4, 0x04, 0xc3] });
            let setup: &[u8] = if WIDE { &[0x8b, 0xc8] } else { &[0x50] };
            let site = after - (setup.len() + JUMP_BYTES);
            let relative = (trigger as isize - after as isize) as i32;
            let prefix = [setup, &[0xe8], &relative.to_le_bytes()].concat();
            let entry = region + 0x080;
            // The harness leaves the value in the accumulator, as the game's own code does at the site.
            let shim: &[u8] = if WIDE { &[0x89, 0xc8] } else { &[0x8b, 0x44, 0x24, 0x04] };
            put(0x080, shim);
            let stub = entry + shim.len();
            let mut code = Vec::new();
            emit_filter(stub, &plan(site, KIND_TRIGGER_DELAY, &prefix), gate, WIDE, &mut code).unwrap();
            std::ptr::copy_nonoverlapping(code.as_ptr(), stub as *mut u8, code.len());
            let mut old = 0;
            assert_ne!(VirtualProtect(region as _, 0x1000, PAGE_EXECUTE_READ, &mut old), 0);
            FlushInstructionCache(GetCurrentProcess(), region as _, 0x1000);
            let run: extern "C" fn(u32) -> u32 = std::mem::transmute(entry);
            assert_eq!(run(7), 1007);
            assert_eq!(run(55), 1055);
            VirtualFree(region as _, 0, MEM_RELEASE);
        }
    }

    /// Patches a synthetic count write the way a mend site is patched and runs it: when the patched write returns, the
    /// count has risen once and the state already stands at what a checkpoint expects, with no other thread involved.
    #[cfg(all(test, windows))]
    #[test]
    fn a_patched_count_write_leaves_the_state_mended_when_it_returns() {
        use crate::instruction::WIDE;
        use bwrapi_layout::{IntegrityLayout, Layout};
        use std::sync::OnceLock;
        use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
        use windows_sys::Win32::System::Memory::{
            VirtualAlloc, VirtualFree, VirtualProtect, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        static CELLS: OnceLock<(usize, IntegrityLayout)> = OnceLock::new();
        member_fn! {
            unsafe fn gate(_kind: u32) {
                let (module, integrity) = CELLS.get().unwrap();
                crate::coexist::mend(*module, integrity);
            }
        }
        unsafe {
            let region = VirtualAlloc(std::ptr::null(), 0x2000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
            assert_ne!(region, 0);
            let (code, data) = (region, region + 0x1000);
            let mut integrity = Layout::SUPPORTED.into_iter().find(|layout| layout.pointer_bytes == 8).unwrap().integrity;
            (integrity.key_cell, integrity.state_cell, integrity.expected_cell, integrity.state_field) = (0x03, 0x10, 0x20, 0x18);
            let object = data + 0x100;
            let word = std::mem::size_of::<usize>();
            std::ptr::copy_nonoverlapping(0x0506_0708usize.to_le_bytes().as_ptr(), (data + 0x03) as *mut u8, word);
            std::ptr::copy_nonoverlapping(object.to_le_bytes().as_ptr(), (data + 0x10) as *mut u8, word);
            let count = (data + 0x20) as *mut u32;
            count.write_volatile(41);
            CELLS.set((data, integrity)).unwrap();
            // inc dword [count]; ret -- rip-relative on x64, absolute on x86.
            let operand = if WIDE { (count as usize).wrapping_sub(code + 6) as u32 } else { count as u32 };
            let site = [&[0xff, 0x05][..], &operand.to_le_bytes(), &[0xc3]].concat();
            std::ptr::copy_nonoverlapping(site.as_ptr(), code as *mut u8, site.len());
            let plan = plan_at(code, KIND_MEND, 0, &site, WIDE).unwrap();
            assert_eq!(plan.prefix_len, 6);
            let stub = code + 0x100;
            let mut out = Vec::new();
            emit_stub(stub, &plan, None, Some(gate as *const () as usize), WIDE, &mut out).unwrap();
            assert!(out.len() <= STUB_SLOT);
            std::ptr::copy_nonoverlapping(out.as_ptr(), stub as *mut u8, out.len());
            std::ptr::copy_nonoverlapping(jump_bytes(code, stub).unwrap().as_ptr(), code as *mut u8, JUMP_BYTES);
            let mut old = 0;
            assert_ne!(VirtualProtect(code as _, 0x1000, PAGE_EXECUTE_READ, &mut old), 0);
            FlushInstructionCache(GetCurrentProcess(), code as _, 0x1000);
            let write: extern "C" fn() = std::mem::transmute(code);
            let state = (object + 0x18) as *const u32;
            let mix = crate::coexist::mix(&integrity, 0x0506_0708);
            for rises in 1..=3 {
                write();
                assert_eq!(count.read_volatile(), 41 + rises);
                assert_eq!(state.read_volatile(), (41 + rises) ^ mix);
            }
            VirtualFree(region as _, 0, MEM_RELEASE);
        }
    }

    /// Patches a synthetic function shaped like the game's last refund write: the write closes it with a return, the next
    /// function starts right behind, and a branch skips to that return. Patched from its lead, the write runs between the
    /// gates, the branch still lands on the return and the next function is untouched.
    #[cfg(all(test, windows))]
    #[test]
    fn a_patched_write_leaves_the_branch_target_and_the_next_function_whole() {
        use crate::instruction::WIDE;
        use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
        use windows_sys::Win32::System::Memory::{
            VirtualAlloc, VirtualFree, VirtualProtect, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        unsafe {
            let region = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
            let data = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as usize;
            assert!(region != 0 && data != 0);
            let put = |off: usize, bytes: &[u8]| std::ptr::copy_nonoverlapping(bytes.as_ptr(), (region + off) as *mut u8, bytes.len());
            let cell = data + 0x30;
            // A gate copies the cell into its slot.
            let gate = |slot: usize| -> Vec<u8> {
                if WIDE {
                    [&[0x48, 0xb8][..], &(cell as u64).to_le_bytes(), &[0x8b, 0x10, 0x48, 0xb8], &(slot as u64).to_le_bytes(), &[0x89, 0x10, 0xc3]]
                        .concat()
                } else {
                    [&[0x8b, 0x15][..], &(cell as u32).to_le_bytes(), &[0x89, 0x15], &(slot as u32).to_le_bytes(), &[0xc3]].concat()
                }
            };
            let (before, after) = (region, region + 0x40);
            put(0, &gate(data));
            put(0x40, &gate(data + 4));
            // (cell base, value, skip): ecx = base, eax = value, edx = skip; then test edx, edx; jne to the return;
            // sar eax, 2; add [rcx+0x30], eax; ret; and the next function: mov eax, 0x1234; ret.
            let arguments: &[u8] =
                if WIDE { &[0x89, 0xd0, 0x44, 0x89, 0xc2] } else { &[0x8b, 0x4c, 0x24, 0x04, 0x8b, 0x44, 0x24, 0x08, 0x8b, 0x54, 0x24, 0x0c] };
            let body = [0x85, 0xd2, 0x75, 0x06, 0xc1, 0xf8, 0x02, 0x01, 0x41, 0x30, 0xc3, 0xb8, 0x34, 0x12, 0x00, 0x00, 0xc3];
            let function = region + 0x100;
            put(0x100, &[arguments, &body].concat());
            let next = function + arguments.len() + 11;
            let site = function + arguments.len() + 4;
            let code = std::slice::from_raw_parts(site as *const u8, 13);
            assert!(plan_at(site + 3, 2, 0, code.get(3..).unwrap(), WIDE).is_none());
            let plan = plan_at(site, 2, 3, code, WIDE).unwrap();
            let stub = region + 0x200;
            let mut out = Vec::new();
            emit_stub(stub, &plan, Some(before), Some(after), WIDE, &mut out).unwrap();
            std::ptr::copy_nonoverlapping(out.as_ptr(), stub as *mut u8, out.len());
            std::ptr::copy_nonoverlapping(jump_bytes(site, stub).unwrap().as_ptr(), site as *mut u8, JUMP_BYTES);
            let mut old = 0;
            assert_ne!(VirtualProtect(region as _, 0x1000, PAGE_EXECUTE_READ, &mut old), 0);
            FlushInstructionCache(GetCurrentProcess(), region as _, 0x1000);
            let refund: extern "C" fn(usize, i32, i32) = std::mem::transmute(function);
            let next: extern "C" fn() -> u32 = std::mem::transmute(next);
            let read = |at: usize| (at as *const i32).read_volatile();
            (cell as *mut i32).write_volatile(100);
            refund(data, 8, 0);
            assert_eq!((read(data), read(data + 4), read(cell)), (100, 102, 102));
            (data as *mut i32).write_volatile(0);
            (data as *mut i32).add(1).write_volatile(0);
            refund(data, 8, 1);
            assert_eq!((read(data), read(data + 4), read(cell)), (0, 0, 102));
            assert_eq!(next(), 0x1234);
            VirtualFree(region as _, 0, MEM_RELEASE);
            VirtualFree(data as _, 0, MEM_RELEASE);
        }
    }
}
