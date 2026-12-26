use std::ffi::{c_char, c_void, CStr};
use std::panic::AssertUnwindSafe;

use super::{global_failure, guarded, guarded_global, invalid, platform, slice, BwrSession, BwrStatus};

constants! {
    /// `bwr_image_game` and `bwr_picture_read` kinds: the game's own pictures, read from its data, straight RGBA. The icons and wireframes are white and gray masks the game colors as it draws them: the sprite's `color` is multiplied into them, and with `BWR_IMAGE_FLAG_TINT` they are drawn wholly in it.
    /// - `COMMAND_ICON`: A command card icon; a unit type's icon is the one of its unit type id.
    /// - `WIREFRAME`: The wireframe of one selected unit, of its unit type id: a strip of square frames side by side, the parts to color by hit points first.
    /// - `GROUP_WIREFRAME`: The small wireframe of a unit in a selected group.
    /// - `TRANSPORT_WIREFRAME`: The wireframe of a unit inside a transport.
    /// - `UNIT`: A frame of a sprite picture without its team color: `id` is the images.dat number shifted 16 bits up, plus the frame.
    pub const GAME_IMAGES: [(&str, u32); 5] = {
        use bwrapi_protocol::draw::game_image::*;
        [
            ("COMMAND_ICON", COMMAND_ICON),
            ("WIREFRAME", WIREFRAME),
            ("GROUP_WIREFRAME", GROUP_WIREFRAME),
            ("TRANSPORT_WIREFRAME", TRANSPORT_WIREFRAME),
            ("UNIT", UNIT),
        ]
    };
}

constants! {
    /// `bwr_image_set`, `bwr_image_share`, `bwr_image_game` and `bwr_picture_read` flags, a bit each, OR them to give several.
    /// - `PREMULTIPLIED`: The color of each pixel is already multiplied by its alpha.
    /// - `NEAREST`: Drawn into a rectangle of another size, each pixel takes the nearest pixel of the image, for pixel art; without it the image is smoothed and shrinks without shimmer.
    /// - `TINT`: Only for the game's own pictures (`bwr_image_game`, `bwr_picture_read`), whose pixels the caller does not hold: the picture's brightness becomes how much of each pixel it covers, the brightest pixel of the picture fully, and its pixels white, so a sprite draws it wholly in its `color`, as bright as that color, where without the flag the color is multiplied into the picture's own gray.
    /// - `SD`: Only for the game's own pictures: the picture comes from the game's SD art (a command icon of 32 pixels at most) whether the game draws SD or HD; without it `bwr_image_game` takes the art the game draws in and `bwr_picture_read` the HD art.
    pub const IMAGE_FLAGS: [(&str, u32); 4] = {
        use bwrapi_protocol::draw::image_flag::*;
        [("PREMULTIPLIED", PREMULTIPLIED), ("NEAREST", NEAREST), ("TINT", TINT), ("SD", SD)]
    };
}
constants! {
    /// `bwr_image_state` values.
    /// - `NONE`: The session has set no image of the number.
    /// - `PENDING`: Set and not drawn yet: its texture is being made, the in-game DLL has not taken it from the session's process yet, or the game's device that opens a shared texture is not known yet. Sprites of it draw the image it replaces, or nothing.
    /// - `READY`: Sprites draw it.
    /// - `FAILED`: It cannot be drawn: the memory or the game's device could not make its texture, the device could not open the shared texture, the game's data could not give the picture of `bwr_image_game`, or the in-game DLL could not reach the pixels or the handle the session handed over. Sprites of it draw nothing.
    pub const IMAGE_STATES: [(&str, u32); 4] = {
        use bwrapi_protocol::draw::image_state::*;
        [("NONE", NONE), ("PENDING", PENDING), ("READY", READY), ("FAILED", FAILED)]
    };
}

export! {
    /// Sets image `image` of `session` to the `width` by `height` pixels at
    /// `pixels`: 4 bytes R, G, B, A in memory order for each pixel, top row first, the alpha not multiplied into the
    /// colors unless `flags` has `BWR_IMAGE_FLAG_PREMULTIPLIED`. `flags` are the `BWR_IMAGE_FLAG_*` bits. The sprites of the
    /// session's lists (`BWR_SHAPE_SPRITE`) draw it once it is ready, a few milliseconds after the call as a rule, and
    /// draw it clean however far they shrink it. The pixels are copied before the call returns. Setting a number again
    /// replaces the image, in the sprites already drawn too, which draw the image it replaces until the new one is ready;
    /// a NULL `pixels` removes it, and closing the session removes all of its images. Every session has its own numbers,
    /// which `bwr_image_share` shares. An image the memory or the game's device cannot make ready draws nothing;
    /// `bwr_image_state` tells when it is ready or failed. A `bwr_open` session of another process copies the pixels
    /// once into shared memory, which the in-game DLL draws from as they lie, and keeps no copy of its own.
    ///
    /// Image numbers start at 1: 0 names no image, as a sprite's `image` 0 draws nothing.
    ///
    /// Fails with `BWR_INVALID` when `image` is 0, `flags` has a bit no `BWR_IMAGE_FLAG_*` sets or `BWR_IMAGE_FLAG_TINT` or `SD`, or `pixels` is not NULL and
    /// `width` or `height` is 0 or above 16384; with `BWR_FAILED`, keeping the image the number had, when the memory
    /// cannot hold a copy of the pixels; and as `bwr_draw` does when the game cannot be reached. A session holds any
    /// number of images.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `pixels` is NULL or holds `width * height * 4` bytes.
    pub unsafe extern "C" fn bwr_image_set(
        session: *mut BwrSession,
        image: u32,
        width: u32,
        height: u32,
        pixels: *const u8,
        #[csharp = "BwrImageFlags flags"] flags: u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if image == 0 {
                return invalid(session, IMAGE_ZERO);
            }
            if flags & !IMAGE_FLAG_BITS != 0 {
                return invalid(session, "flags has a bit no BWR_IMAGE_FLAG_ sets, or TINT or SD, which only the game's own pictures take");
            }
            if pixels.is_null() {
                return platform::image_set(session, image, 0, 0, None, flags);
            }
            if !(1..=IMAGE_SIDE_LIMIT).contains(&width) || !(1..=IMAGE_SIDE_LIMIT).contains(&height) {
                return invalid(session, "width and height are 1 to 16384");
            }
            let (width, height) = (width as usize, height as usize);
            platform::image_set(session, image, width, height, Some(slice(pixels, width * height * 4)), flags)
        })
    }
}

export! {
    /// Makes image `image` of `session` the Direct3D 11 texture a process
    /// shares by `handle`, in place of what `bwr_image_set` gave that number. The sprites of the session's lists
    /// (`BWR_SHAPE_SPRITE`) then draw what the texture holds at each screen update, with no copy: what the other process
    /// draws into it shows from the next screen update on. The texture's colors are taken as R, G, B, A, the alpha not
    /// multiplied into them unless `flags` has `BWR_IMAGE_FLAG_PREMULTIPLIED`; `flags` are the `BWR_IMAGE_FLAG_*` bits. Nothing
    /// waits for the other process: a screen update may show a scene it is still drawing. `handle` is an NT handle of
    /// `IDXGIResource1::CreateSharedHandle` (a texture made with `D3D11_RESOURCE_MISC_SHARED_NTHANDLE`) valid in the
    /// calling process; the handles of `IDXGIResource::GetSharedHandle` are not taken. The session keeps the texture
    /// until it sets the number again, removes it with `bwr_image_set` and a NULL `pixels`, or closes, or until the game
    /// makes its renderer anew.
    ///
    /// The game's Direct3D 11 device is taken at the game's next screen update after the first call that needs it: this
    /// call, `bwr_image_set` with pixels, or `bwr_draw` with a sprite or a `BWR_RESOLUTION_RENDER` list. On a
    /// `bwr_open_self` session a call made before that update fails with `BWR_FAILED`, and a call after it finds the
    /// device.
    ///
    /// A `bwr_open` session of another process hands the handle to the in-game DLL and returns: the DLL opens the texture
    /// as soon as it knows the game's device, and `bwr_image_state` tells whether it could. The handle goes over as the
    /// DLL's own copy, which the DLL takes from this process (the game needs the right to duplicate this process's
    /// handles); the caller may close its handle once the call returned.
    ///
    /// Fails with `BWR_INVALID` when `image` is 0, `handle` is NULL or not a handle of this process, or `flags` has a bit
    /// no `BWR_IMAGE_FLAG_*` sets or `BWR_IMAGE_FLAG_TINT` or `SD`; on a `bwr_open_self`
    /// session with `BWR_FAILED` while the game's device is not known yet, as above, and when the device cannot open a
    /// texture by `handle` (the message tells these apart), and with `BWR_UNSUPPORTED` when this process runs no frame
    /// hook and when the game renders without Direct3D 11 or its device cannot draw the texture; and on a `bwr_open`
    /// session as `bwr_draw` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_image_share(session: *mut BwrSession, image: u32, handle: *mut c_void, #[csharp = "BwrImageFlags flags"] flags: u32) -> BwrStatus {
        guarded(session, |session| {
            if image == 0 {
                return invalid(session, IMAGE_ZERO);
            }
            if handle.is_null() {
                return invalid(session, "handle is NULL");
            }
            if flags & !IMAGE_FLAG_BITS != 0 {
                return invalid(session, "flags has a bit no BWR_IMAGE_FLAG_ sets, or TINT or SD, which only the game's own pictures take");
            }
            platform::image_share(session, image, handle, flags)
        })
    }
}

export! {
    /// Writes to `*out_state` how image `image` of `session` stands (`BWR_IMAGE_STATE_*`): set or not, its texture
    /// being made, ready, or failed. An image of `bwr_image_set` is made into a texture on a worker thread a few
    /// milliseconds after the call; a texture of `bwr_image_share` that a `bwr_open` session handed over waits for the
    /// in-game DLL to open it. While the game's Direct3D 11 device is not used the images are drawn as they are, so an
    /// image is ready at once.
    ///
    /// Fails with `BWR_INVALID` for an `image` of 0 or a NULL `out_state`, and as `bwr_draw` does when the game cannot
    /// be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out_state` is valid for one write.
    pub unsafe extern "C" fn bwr_image_state(session: *mut BwrSession, image: u32, #[csharp = "out BwrImageState state"] out_state: *mut u32) -> BwrStatus {
        guarded(session, |session| {
            if out_state.is_null() {
                return invalid(session, "out_state is NULL");
            }
            *out_state = named!(IMAGE_STATES, "NONE");
            if image == 0 {
                return invalid(session, IMAGE_ZERO);
            }
            match platform::image_state(session, image) {
                Ok(state) => {
                    *out_state = state;
                    BwrStatus::Ok
                }
                Err(status) => status,
            }
        })
    }
}

const IMAGE_FLAG_BITS: u32 = named!(IMAGE_FLAGS, "PREMULTIPLIED") | named!(IMAGE_FLAGS, "NEAREST");
const PICTURE_FLAG_BITS: u32 = named!(IMAGE_FLAGS, "TINT") | named!(IMAGE_FLAGS, "SD");
const GAME_IMAGE_FLAG_BITS: u32 = IMAGE_FLAG_BITS | PICTURE_FLAG_BITS;
const IMAGE_ZERO: &str = "image 0 names no image: number the images from 1";

/// The widest and tallest texture every Direct3D 11 device makes.
const IMAGE_SIDE_LIMIT: u32 = 16384;

export! {
    /// Sets image `image` of `session` to the game's own picture `id` of the kind `kind` (`BWR_GAME_IMAGE_*`), read from
    /// the game's data in the art the game draws in, as `bwr_image_set` sets pixels: the sprites of the session's lists
    /// (`BWR_SHAPE_SPRITE`) draw it, `bwr_image_state` tells when it is ready, and `flags` are the `BWR_IMAGE_FLAG_*`
    /// bits. A game that draws SD gives the SD pictures (a command icon of 32 pixels at most), as `BWR_IMAGE_FLAG_SD`
    /// does in any game. One that draws HD gives the command icons and the group and transport wireframes at full size
    /// (an icon of 128 pixels at most), and the wireframes of `WIREFRAME` and the `UNIT` pictures at half size (a
    /// wireframe frame of 128 pixels), as their full-size files are a hundred megabytes and tens of megabytes per
    /// picture. A sprite of another size scales the picture smoothly, and with `BWR_CAP_COMPOSER` one drawn smaller than
    /// the picture does not shimmer (see `BWR_IMAGE_FLAG_NEAREST`); `bwr_picture_read` hands out the same pictures'
    /// pixels at a size of the caller's. A thread of the in-game DLL reads the game's files and
    /// decodes the picture after the call returns, and reads it again when the game changes between SD and HD; the image
    /// the number had shows until then. `bwr_image_state` is `BWR_IMAGE_STATE_PENDING` until the picture shows, and
    /// `BWR_IMAGE_STATE_FAILED` when the game's data cannot be opened, has no picture of `id` (past the frames of its file) or
    /// holds it in a format this build does not read. A `bwr_open` session of another process hands the kind and the
    /// id to the in-game DLL.
    ///
    /// Fails with `BWR_INVALID` when `image` is 0, `kind` is not a `BWR_GAME_IMAGE_*` value or `flags` has a bit no
    /// `BWR_IMAGE_FLAG_*` sets; with `BWR_UNSUPPORTED`
    /// for a `bwr_open_self` session in a process that runs no frame hook; and as `bwr_draw` does when the game cannot be
    /// reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_image_game(
        session: *mut BwrSession,
        image: u32,
        #[csharp = "BwrGameImage kind"] kind: u32,
        id: u32,
        #[csharp = "BwrImageFlags flags"] flags: u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if image == 0 {
                return invalid(session, IMAGE_ZERO);
            }
            if !GAME_IMAGES.entries.iter().any(|(_, known)| *known == kind) {
                return invalid(session, "kind is not a BWR_GAME_IMAGE_* value");
            }
            if flags & !GAME_IMAGE_FLAG_BITS != 0 {
                return invalid(session, "flags has a bit no BWR_IMAGE_FLAG_ sets");
            }
            platform::image_game(session, image, kind, id, flags)
        })
    }
}

abi_struct! {
    /// One picture of `bwr_picture_read`, in the order of the ids asked for.
    #[repr(C)]
    pub struct BwrPicture {
        /// The id asked for.
        pub id: u32,
        /// `BWR_OK`, `BWR_INVALID` when the game's data has no picture of the id (past the frames of its file), or
        /// `BWR_FAILED` when the data could not give it (a file missing or damaged, a format this build does not read,
        /// not enough memory).
        #[csharp = "BwrStatus"]
        pub status: u32,
        /// Width in pixels; 0 when `status` is not `BWR_OK`.
        pub width: u32,
        /// Height in pixels; 0 when `status` is not `BWR_OK`.
        pub height: u32,
        /// `width * height` pixels of 4 bytes R, G, B, A, the top row first, straight alpha; NULL when `status` is not
        /// `BWR_OK`.
        pub rgba: *const u8,
    }
}

abi_struct! {
    /// The pictures of one `bwr_picture_read`, held until `bwr_picture_release`.
    #[repr(C)]
    pub struct BwrPictures {
        /// The bytes of this header `bwrapi.dll` wrote.
        pub size: u32,
        /// The pictures at `pictures`, one per id asked for.
        pub count: u32,
        /// The bytes of each `BwrPicture` at `pictures`: step by it, as a later minor version may add fields at the end.
        pub picture_size: u32,
        /// Always 0.
        pub reserved: u32,
        /// `count` pictures of `picture_size` bytes each.
        pub pictures: *const BwrPicture,
    }
}

const _: () = {
    use std::mem::{offset_of, size_of};
    let pointer = size_of::<usize>();
    assert!(offset_of!(BwrPicture, rgba) == 16 && size_of::<BwrPicture>() == 16 + pointer);
    assert!(offset_of!(BwrPictures, pictures) == 16 && size_of::<BwrPictures>() == 16 + pointer);
};

/// A picture `bwr_picture_read` read, or why it could not.
pub(crate) type ReadPicture = Result<(u32, u32, Vec<u8>), BwrStatus>;

/// What `bwr_picture_read` hands out; `view` comes first so the pictures pointer is the lease pointer.
#[repr(C)]
struct PicturesLease {
    view: BwrPictures,
    _rows: Vec<BwrPicture>,
    _pixels: Vec<Vec<u8>>,
}

export! {
    /// Reads the game's own pictures `ids` (`count` of them) of the kind `kind` (`BWR_GAME_IMAGE_*`, `id` as
    /// `bwr_image_game` takes it) from the data of the game install `game`, and hands out their pixels in
    /// `*out_pictures` (NULL on failure), held until `bwr_picture_release`. `game` is the game's executable, as
    /// `BwrStartOptions.executable` or the image path of a running game's process names it, or the install folder
    /// (the one that holds `.build.info`), UTF-8; NULL is the executable of the calling process, for a module inside
    /// the game.
    ///
    /// These are the pictures `bwr_image_game` draws, from the same files: the HD art, read in the size that holds at
    /// least `max_side` pixels on the picture's longer side where the data has one (the command icons are 128 pixels at
    /// most, their half-size files 64), or with `BWR_IMAGE_FLAG_SD` the SD art; each picture larger than `max_side` is
    /// scaled down so its longer side is `max_side`, each pixel the average of the area it covers, and a smaller one
    /// stays as it is. `max_side` 0 gives the pictures as the data holds them. `flags` takes `BWR_IMAGE_FLAG_TINT` and
    /// `BWR_IMAGE_FLAG_SD`, which turn the pictures as they turn those of `bwr_image_game`. A picture the data cannot
    /// give has its own status in its `BwrPicture`; the others are read.
    ///
    /// It needs no session, no running game and no in-game DLL: it reads the install's data files in the calling
    /// thread and returns once they are read and decoded, which a command icon file takes some milliseconds for and a
    /// unit picture file tens of milliseconds (a full-size one is tens of megabytes). Keep it off a frame callback; a
    /// program reads many pictures of one kind in one call, which reads each of their files once. Any thread may call;
    /// `bwr_last_error(NULL)` on that thread gives the reason of a failure.
    ///
    /// Fails with `BWR_INVALID` when `out_pictures` is NULL, `game` is not UTF-8, `kind` is not a `BWR_GAME_IMAGE_*`
    /// value, `flags` has a bit other than `BWR_IMAGE_FLAG_TINT` and `SD`, or `ids` is NULL with a `count` above 0;
    /// with `BWR_FAILED` when no install holds `game` or its data cannot be opened; and with `BWR_UNSUPPORTED` on a
    /// system other than Windows.
    ///
    /// # Safety
    /// `game` is NULL or NUL-terminated; `ids` is NULL or holds `count` ids; `out_pictures` is NULL or valid for a
    /// write.
    pub unsafe extern "C" fn bwr_picture_read(
        #[csharp = "string? game"] game: *const c_char,
        #[csharp = "BwrGameImage kind"] kind: u32,
        ids: *const u32,
        count: u32,
        max_side: u32,
        #[csharp = "BwrImageFlags flags"] flags: u32,
        #[csharp = "out BwrPictures* pictures"] out_pictures: *mut *const BwrPictures,
    ) -> BwrStatus {
        if !out_pictures.is_null() {
            *out_pictures = std::ptr::null();
        }
        guarded_global(|| {
            if out_pictures.is_null() {
                return global_failure(BwrStatus::Invalid, "out_pictures is NULL");
            }
            let game = match (!game.is_null()).then(|| CStr::from_ptr(game).to_str()).transpose() {
                Ok(Some(game)) => std::path::PathBuf::from(game),
                Ok(None) => match std::env::current_exe() {
                    Ok(exe) => exe,
                    Err(error) => return global_failure(BwrStatus::Failed, format!("the path of this process is unknown: {error}")),
                },
                Err(_) => return global_failure(BwrStatus::Invalid, "game is not UTF-8"),
            };
            if !GAME_IMAGES.entries.iter().any(|(_, known)| *known == kind) {
                return global_failure(BwrStatus::Invalid, "kind is not a BWR_GAME_IMAGE_* value");
            }
            if flags & !PICTURE_FLAG_BITS != 0 {
                return global_failure(BwrStatus::Invalid, "flags has a bit other than BWR_IMAGE_FLAG_TINT and SD");
            }
            if ids.is_null() && count > 0 {
                return global_failure(BwrStatus::Invalid, "ids is NULL with a count above 0");
            }
            let ids = if count == 0 { &[][..] } else { std::slice::from_raw_parts(ids, count as usize) };
            let read = match platform::picture_read(&game, kind, ids, max_side, flags) {
                Ok(read) => read,
                Err((status, why)) => return global_failure(status, why),
            };
            let mut rows = Vec::with_capacity(read.len());
            let mut pixels = Vec::with_capacity(read.len());
            for (&id, picture) in ids.iter().zip(read) {
                match picture {
                    Ok((width, height, rgba)) => {
                        rows.push(BwrPicture { id, status: BwrStatus::Ok as u32, width, height, rgba: rgba.as_ptr() });
                        pixels.push(rgba);
                    }
                    Err(status) => {
                        rows.push(BwrPicture { id, status: status as u32, width: 0, height: 0, rgba: std::ptr::null() });
                    }
                }
            }
            let view = BwrPictures {
                size: std::mem::size_of::<BwrPictures>() as u32,
                count: rows.len() as u32,
                picture_size: std::mem::size_of::<BwrPicture>() as u32,
                reserved: 0,
                pictures: rows.as_ptr(),
            };
            *out_pictures = Box::into_raw(Box::new(PicturesLease { view, _rows: rows, _pixels: pixels })).cast::<BwrPictures>();
            BwrStatus::Ok
        })
    }
}

export! {
    /// Releases the pictures of `bwr_picture_read`; NULL does nothing. Any thread may call.
    ///
    /// # Safety
    /// `pictures` is NULL or from `bwr_picture_read` and not released before.
    pub unsafe extern "C" fn bwr_picture_release(pictures: *const BwrPictures) {
        if !pictures.is_null() {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| drop(Box::from_raw(pictures.cast_mut().cast::<PicturesLease>()))));
        }
    }
}
