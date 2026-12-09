//! Ask the platform's font service which installed faces have a name.
//!
//! On Windows, loveletter asks DirectWrite's collection of the system's
//! fonts. The collection holds every face that a Windows app can use,
//! wherever its file lies. DirectWrite finds a family by any of its names,
//! in any language, so `微软雅黑` finds Microsoft YaHei.
//!
//! On macOS and Linux, loveletter asks Core Text and fontconfig through
//! their own programs (`osascript` and `fc-list`), so this module has no
//! body there. [`Face`] is the same on every platform, so the code that
//! reads the service's answer is the same too.

use std::path::PathBuf;

/// One installed face, as the font service names it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Face {
    /// The file that holds the face.
    pub path: PathBuf,
    /// Which face of the file, first is 0 (a `.ttc` holds several).
    pub index: u32,
    /// The face's family and style names, in pairs, in every language that
    /// its file names them in. Each naming scheme gives its own pairs: the
    /// service's own (`Segoe UI` and `Semibold`), the typographic ones, and
    /// the ones that older Windows programs use (`Segoe UI Semibold` and
    /// `Regular`).
    pub names: Vec<(String, String)>,
    /// Its full names and its PostScript name.
    pub other_names: Vec<String>,
    /// Whether the face is the default instance of its file. A variable font
    /// holds one set of outlines, and the service makes its named instances
    /// (`Bahnschrift Bold`) from it. A program that reads the file reads the
    /// default instance, whatever instance was named.
    pub default_instance: bool,
}

#[cfg(windows)]
pub use direct_write::FontService;

#[cfg(windows)]
mod direct_write {
    use std::ffi::{OsString, c_void};
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_AXIS_VALUE, DWRITE_FONT_SIMULATIONS_NONE,
        DWRITE_INFORMATIONAL_STRING_FULL_NAME, DWRITE_INFORMATIONAL_STRING_ID,
        DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME,
        DWRITE_INFORMATIONAL_STRING_TYPOGRAPHIC_FAMILY_NAMES,
        DWRITE_INFORMATIONAL_STRING_TYPOGRAPHIC_SUBFAMILY_NAMES,
        DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES,
        DWRITE_INFORMATIONAL_STRING_WIN32_SUBFAMILY_NAMES, DWriteCreateFactory, IDWriteFactory,
        IDWriteFont, IDWriteFontCollection, IDWriteFontFace, IDWriteFontFace5, IDWriteFontFile,
        IDWriteLocalFontFileLoader, IDWriteLocalizedStrings,
    };
    use windows::core::{BOOL, HSTRING, Interface};

    use super::Face;

    /// DirectWrite's collection of the fonts installed on this machine.
    #[derive(Debug)]
    pub struct FontService {
        collection: IDWriteFontCollection,
    }

    impl FontService {
        /// Open the collection. An error when DirectWrite cannot be asked.
        pub fn open() -> io::Result<Self> {
            // SAFETY: the call takes the factory type alone and returns a new
            // reference to the shared factory, which windows-rs checks.
            let factory: IDWriteFactory =
                unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }?;
            let mut collection = None;
            // SAFETY: `collection` is a live place for the one pointer that
            // the call writes; false asks for no update check.
            unsafe { factory.GetSystemFontCollection(&raw mut collection, false) }?;
            let collection = collection.ok_or_else(|| {
                io::Error::other("DirectWrite gave no collection of the system's fonts")
            })?;
            Ok(Self { collection })
        }

        /// The faces of the installed family that `family` names, in any
        /// language and without regard to case. Empty when no family has
        /// that name. A face that DirectWrite makes bolder or slanted
        /// itself is left out: no file holds its outlines. So is a face
        /// whose file is not on this machine's disks.
        pub fn family_faces(&self, family: &str) -> io::Result<Vec<Face>> {
            let (mut at, mut exists) = (0u32, BOOL(0));
            // SAFETY: the name lives until the call returns, and `at` and
            // `exists` are live places for the two values that it writes.
            unsafe {
                self.collection
                    .FindFamilyName(&HSTRING::from(family), &raw mut at, &raw mut exists)
            }?;
            if !exists.as_bool() {
                return Ok(Vec::new());
            }
            // SAFETY: `at` is the place that FindFamilyName just gave.
            let found = unsafe { self.collection.GetFontFamily(at) }?;
            // SAFETY: the family is a live interface; the call only reads it.
            let family_names = strings(&unsafe { found.GetFamilyNames() }?);
            let mut faces = Vec::new();
            // SAFETY: the family is a live interface; the call only reads it.
            for i in 0..unsafe { found.GetFontCount() } {
                // SAFETY: `i` is below the count that the family gave.
                let Ok(font) = (unsafe { found.GetFont(i) }) else {
                    continue;
                };
                // SAFETY: the font is a live interface; the call only reads it.
                if unsafe { font.GetSimulations() } != DWRITE_FONT_SIMULATIONS_NONE {
                    continue;
                }
                if let Some(face) = face_of(&font, &family_names) {
                    faces.push(face);
                }
            }
            Ok(faces)
        }
    }

    /// The face that `font` stands for, with its file and its names.
    fn face_of(font: &IDWriteFont, family_names: &[String]) -> Option<Face> {
        // SAFETY: the font is a live interface; the call returns a new one.
        let face = unsafe { font.CreateFontFace() }.ok()?;
        let path = file_of(&face)?;
        // SAFETY: the face is a live interface; the call only reads it.
        let index = unsafe { face.GetIndex() };
        // SAFETY: the font is a live interface; the call returns a new one.
        let face_names = unsafe { font.GetFaceNames() }
            .map(|names| strings(&names))
            .unwrap_or_default();
        let mut names = pairs(family_names, &face_names);
        names.extend(pairs(
            &informational(font, DWRITE_INFORMATIONAL_STRING_TYPOGRAPHIC_FAMILY_NAMES),
            &informational(
                font,
                DWRITE_INFORMATIONAL_STRING_TYPOGRAPHIC_SUBFAMILY_NAMES,
            ),
        ));
        names.extend(pairs(
            &informational(font, DWRITE_INFORMATIONAL_STRING_WIN32_FAMILY_NAMES),
            &informational(font, DWRITE_INFORMATIONAL_STRING_WIN32_SUBFAMILY_NAMES),
        ));
        let mut seen = Vec::with_capacity(names.len());
        names.retain(|pair| {
            let new = !seen.contains(pair);
            if new {
                seen.push(pair.clone());
            }
            new
        });
        let mut other_names = informational(font, DWRITE_INFORMATIONAL_STRING_FULL_NAME);
        other_names.extend(informational(
            font,
            DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME,
        ));
        Some(Face {
            path,
            index,
            names,
            other_names,
            default_instance: is_default_instance(&face),
        })
    }

    /// Each family paired with each style.
    fn pairs(families: &[String], styles: &[String]) -> Vec<(String, String)> {
        families
            .iter()
            .flat_map(|family| {
                styles
                    .iter()
                    .map(move |style| (family.clone(), style.clone()))
            })
            .collect()
    }

    /// The file on disk that holds `face`, `None` when its file is not a
    /// local file (a font that a program streams from elsewhere).
    fn file_of(face: &IDWriteFontFace) -> Option<PathBuf> {
        let mut count = 0u32;
        // SAFETY: with no list given, the call writes only the number of
        // files to `count`.
        unsafe { face.GetFiles(&raw mut count, None) }.ok()?;
        if count == 0 {
            return None;
        }
        let mut files: Vec<Option<IDWriteFontFile>> = vec![None; count as usize];
        // SAFETY: the list has room for the `count` files that the call
        // writes.
        unsafe { face.GetFiles(&raw mut count, Some(files.as_mut_ptr())) }.ok()?;
        let file = files.into_iter().next().flatten()?;
        let mut key: *mut c_void = std::ptr::null_mut();
        let mut size = 0u32;
        // SAFETY: `key` and `size` are live places for the two values that
        // the call writes. The key stays valid while `file` lives, which is
        // to the end of this function.
        unsafe { file.GetReferenceKey(&raw mut key, &raw mut size) }.ok()?;
        // SAFETY: the file is a live interface; the call returns a new one.
        let loader: IDWriteLocalFontFileLoader = unsafe { file.GetLoader() }.ok()?.cast().ok()?;
        // SAFETY: the key and its size are the ones that the file gave.
        let length = unsafe { loader.GetFilePathLengthFromKey(key, size) }.ok()? as usize;
        let mut path = vec![0u16; length + 1];
        // SAFETY: the key and its size are the ones that the file gave, and
        // `path` has room for the path and its closing zero.
        unsafe { loader.GetFilePathFromKey(key, size, &mut path) }.ok()?;
        Some(PathBuf::from(OsString::from_wide(&path[..length])))
    }

    /// Whether `face` is the default instance of its file: true for a face
    /// without variations, and for a variable face whose axes stand at
    /// their defaults. Windows before version 1709 has no variable faces,
    /// so a face that cannot answer counts as the default.
    fn is_default_instance(face: &IDWriteFontFace) -> bool {
        let Ok(face) = face.cast::<IDWriteFontFace5>() else {
            return true;
        };
        // SAFETY: the face is a live interface; the call only reads it.
        if !unsafe { face.HasVariations() }.as_bool() {
            return true;
        }
        // SAFETY: the face is a live interface; the call returns a new one.
        let Ok(resource) = (unsafe { face.GetFontResource() }) else {
            return true;
        };
        // SAFETY: both are live interfaces; the calls only read them.
        let (here, axes) = unsafe { (face.GetFontAxisValueCount(), resource.GetFontAxisCount()) };
        let mut values = vec![DWRITE_FONT_AXIS_VALUE::default(); here as usize];
        let mut defaults = vec![DWRITE_FONT_AXIS_VALUE::default(); axes as usize];
        // SAFETY: each list has the length that its interface just gave.
        let read = unsafe {
            face.GetFontAxisValues(&mut values)
                .and_then(|()| resource.GetDefaultFontAxisValues(&mut defaults))
        };
        if read.is_err() {
            return true;
        }
        values.iter().all(|value| {
            defaults
                .iter()
                .find(|default| default.axisTag == value.axisTag)
                .is_none_or(|default| (default.value - value.value).abs() < 0.01)
        })
    }

    /// The strings of one of the font's informational entries, in every
    /// language that the font gives; empty when the font has none.
    fn informational(font: &IDWriteFont, id: DWRITE_INFORMATIONAL_STRING_ID) -> Vec<String> {
        let mut list = None;
        let mut exists = BOOL(0);
        // SAFETY: `list` and `exists` are live places for the two values
        // that the call writes.
        let asked = unsafe { font.GetInformationalStrings(id, &raw mut list, &raw mut exists) };
        match (asked, list) {
            (Ok(()), Some(list)) if exists.as_bool() => strings(&list),
            _ => Vec::new(),
        }
    }

    /// Every string in a DirectWrite list of localized strings, once each.
    fn strings(list: &IDWriteLocalizedStrings) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        // SAFETY: the list is a live interface; the call only reads it.
        for i in 0..unsafe { list.GetCount() } {
            // SAFETY: `i` is below the count that the list gave.
            let Ok(length) = (unsafe { list.GetStringLength(i) }) else {
                continue;
            };
            let mut text = vec![0u16; length as usize + 1];
            // SAFETY: `text` has room for the string and its closing zero.
            if unsafe { list.GetString(i, &mut text) }.is_ok() {
                let text = String::from_utf16_lossy(&text[..length as usize]);
                if !text.is_empty() && !out.contains(&text) {
                    out.push(text);
                }
            }
        }
        out
    }
}
