use std::ffi::{c_char, CStr};

use bwrapi_protocol::requests::{kind, Request};

use super::{global_failure, guarded, guarded_global, invalid, platform, write_text, BwrSession, BwrStatus};

export! {
    /// Has the in-game DLL of the game of `session` read its configuration and apply it to the game: the BWAPI
    /// configuration file `bwapi-data/bwapi.ini` beside the game's executable (or the file `BWAPI_CONFIG_INI` names), each
    /// key of which the variable `BWAPI_CONFIG_<SECTION>__<KEY>` of the game's environment overrides (see
    /// `BwrStartOptions.environment`). It applies the `[auto_menu]` menu automation and its replay save, the `[starcraft]`
    /// seed override and lag drop, and the `[window]` placement. A missing file is BWAPI's defaults. The DLL applies
    /// nothing on its own: a game nobody calls this for keeps the game's own behavior whatever the file says. Once applied,
    /// the settings are read again at every match start and end; calling this again reads the file again, and while a
    /// lobby request has the menus, the auto menu settings it reads wait for the lobby to end.
    ///
    /// It is a request as `bwr_lobby_create` is, from a `bwr_open` session as from a `bwr_open_self` session: the id written
    /// to `*out_id` names it in `bwr_result_poll`, and it ends `BWR_RESULT_OK` once the game thread applied the
    /// configuration, at the thread's next pass. It runs beside the requests that drive the menus. When a code detour the
    /// replay save name or the seed override needs does not stand, the rest still applies and the request ends
    /// `BWR_RESULT_FAILED` naming it; calling again tries it again. Id and failures are those of `bwr_lobby_create`.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out_id` is valid for one write.
    pub unsafe extern "C" fn bwr_config_apply(session: *mut BwrSession, out_id: *mut u64) -> BwrStatus {
        guarded(session, |session| {
            if out_id.is_null() {
                return invalid(session, "out_id is NULL");
            }
            *out_id = 0;
            platform::post(session, Request::new(kind::CONFIG), out_id)
        })
    }
}

export! {
    /// Reads one value of the BWAPI configuration as `bwr_config_apply` reads
    /// it, in the calling process: the variable `BWAPI_CONFIG_<SECTION>__<KEY>` when it is set, else the key
    /// in the file `BWAPI_CONFIG_INI` names or in `bwapi-data/bwapi.ini` beside the
    /// executable of this process. Writes the value to `buffer` and its length to
    /// `*out_length` as every call that writes text does (see Text in the
    /// overview); a key that is not set is the empty string. Fails with
    /// `BWR_INVALID` for a NULL or non-UTF-8 `section` or `key`, a NULL
    /// `out_length`, or a NULL `buffer` with a `capacity` above 0.
    ///
    /// # Safety
    /// `section` and `key` are NUL-terminated strings; `buffer` is valid for
    /// `capacity` bytes of writes and `out_length` for one write.
    pub unsafe extern "C" fn bwr_config_string(
        section: *const c_char,
        key: *const c_char,
        buffer: *mut c_char,
        capacity: u32,
        out_length: *mut u32,
    ) -> BwrStatus {
        guarded_global(|| {
            if section.is_null() || key.is_null() || out_length.is_null() || (buffer.is_null() && capacity != 0) {
                return global_failure(BwrStatus::Invalid, "section, key and out_length must not be NULL, nor buffer with a capacity");
            }
            let (Ok(section), Ok(key)) = (CStr::from_ptr(section).to_str(), CStr::from_ptr(key).to_str()) else {
                return global_failure(BwrStatus::Invalid, "section and key must be UTF-8");
            };
            write_text(&platform::config_string(section, key), buffer, capacity, out_length);
            BwrStatus::Ok
        })
    }
}

export! {
    /// Reads one integer of the BWAPI configuration: the variable
    /// `BWAPI_CONFIG_<SECTION>__<KEY>` when it is set, else the key in the file
    /// `BWAPI_CONFIG_INI` names or in `bwapi-data/bwapi.ini` beside the executable
    /// of this process. The file value reads as the Windows profile API reads an
    /// integer. Writes the value to `*value`, or `default_value` when the key is
    /// not set. Fails with `BWR_INVALID` for a NULL or non-UTF-8 `section` or
    /// `key`, or a NULL `value`.
    ///
    /// # Safety
    /// `section` and `key` are NUL-terminated strings; `value` is valid for one write.
    pub unsafe extern "C" fn bwr_config_int(section: *const c_char, key: *const c_char, default_value: i32, value: *mut i32) -> BwrStatus {
        guarded_global(|| {
            if section.is_null() || key.is_null() || value.is_null() {
                return global_failure(BwrStatus::Invalid, "section, key and value must not be NULL");
            }
            let (Ok(section), Ok(key)) = (CStr::from_ptr(section).to_str(), CStr::from_ptr(key).to_str()) else {
                return global_failure(BwrStatus::Invalid, "section and key must be UTF-8");
            };
            *value = platform::config_int(section, key, default_value);
            BwrStatus::Ok
        })
    }
}

export! {
    /// Writes to `*value` the instance number of this process, BWAPI's `instanceID`:
    /// the number of running processes of this executable, this one included, so
    /// the first game is 1. Fails with `BWR_INVALID` for a NULL `value`.
    ///
    /// # Safety
    /// `value` is valid for one write.
    pub unsafe extern "C" fn bwr_instance_number(value: *mut u32) -> BwrStatus {
        guarded_global(|| {
            if value.is_null() {
                return global_failure(BwrStatus::Invalid, "value must not be NULL");
            }
            *value = platform::instance_number();
            BwrStatus::Ok
        })
    }
}
