//! Що Windows знає про пристрої Bluetooth: чи під'єднано та який заряд. Самим пристроям нічого не
//! надсилається. Властивості ті самі, що читає AULA Toolkit (`bluetoothBattery.ts`).

/// Під'єднаний зараз пристрій.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nearby {
    /// `None` - Windows заряду ще не знає.
    pub battery: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Known {
    name: String,
    connected: bool,
    battery: Option<u8>,
}

/// Під'єднаний пристрій, у назві якого є одне з `names`.
#[cfg(windows)]
pub fn find(names: &[&str]) -> Option<Nearby> {
    pick(&windows_list::all(&windows_list::BLUETOOTH), names)
}

/// Одна клавіатура може мати кілька записів, по одному на канал: беремо під'єднаний, краще із зарядом.
fn pick(all: &[Known], names: &[&str]) -> Option<Nearby> {
    let ours = |k: &&Known| {
        let name = k.name.to_lowercase();
        k.connected && names.iter().any(|n| name.contains(&n.to_lowercase()))
    };
    let found = all
        .iter()
        .filter(ours)
        .max_by_key(|k| k.battery.is_some())?;
    Some(Nearby {
        battery: found.battery.map(|b| b.min(100)),
    })
}

#[cfg(windows)]
mod windows_list {
    use super::Known;
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Properties::{
        DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING, DEVPROPTYPE,
    };
    use windows::Win32::Foundation::DEVPROPKEY;
    use windows::core::{GUID, PCWSTR};

    /// Клас пристроїв Bluetooth.
    pub const BLUETOOTH: GUID = GUID::from_u128(0xe0cbf06c_cd8b_4647_bb8a_263b43f0f974);
    const NAME: DEVPROPKEY = key(0xa45c254e_df1c_4efd_8020_67d146a850e0, 14);
    const CONNECTED: DEVPROPKEY = key(0x83da6326_97a6_4088_9453_a1923f573b29, 15);
    const BATTERY: DEVPROPKEY = key(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5, 2);

    const fn key(fmtid: u128, pid: u32) -> DEVPROPKEY {
        DEVPROPKEY {
            fmtid: GUID::from_u128(fmtid),
            pid,
        }
    }

    pub fn all(class: &GUID) -> Vec<Known> {
        let one = |id: &[u16]| {
            let node = locate(id)?;
            let (kind, name) = property(node, &NAME)?;
            Some(Known {
                name: text(&name).filter(|_| kind == DEVPROP_TYPE_STRING)?,
                connected: property(node, &CONNECTED)
                    .is_some_and(|(t, v)| t == DEVPROP_TYPE_BOOLEAN && v.first() != Some(&0)),
                battery: property(node, &BATTERY)
                    .filter(|(t, _)| *t == DEVPROP_TYPE_BYTE)
                    .and_then(|(_, v)| v.first().copied()),
            })
        };
        ids(class).split(|c| *c == 0).filter_map(one).collect()
    }

    /// Назви наявних пристроїв класу підряд, кожна з нулем наприкінці.
    fn ids(class: &GUID) -> Vec<u16> {
        let filter: Vec<u16> = format!("{{{class:?}}}\0").encode_utf16().collect();
        let filter = PCWSTR(filter.as_ptr());
        let flags = CM_GETIDLIST_FILTER_CLASS | CM_GETIDLIST_FILTER_PRESENT;
        let mut size = 0;
        // SAFETY: рядок закінчується нулем і живе до кінця функції, розмір буфера передає сам зріз.
        unsafe {
            if CM_Get_Device_ID_List_SizeW(&mut size, filter, flags) != CR_SUCCESS {
                return vec![];
            }
            let mut list = vec![0; size as usize];
            if CM_Get_Device_ID_ListW(filter, &mut list, flags) != CR_SUCCESS {
                return vec![];
            }
            list
        }
    }

    fn locate(id: &[u16]) -> Option<u32> {
        if id.is_empty() {
            return None;
        }
        let id: Vec<u16> = id.iter().copied().chain([0]).collect();
        let mut node = 0;
        // SAFETY: рядок закінчується нулем і живе довше за виклик.
        let result =
            unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) };
        (result == CR_SUCCESS).then_some(node)
    }

    fn property(node: u32, key: &DEVPROPKEY) -> Option<(DEVPROPTYPE, Vec<u8>)> {
        // Назви коротші, а решта - один байт. Довше значення просто не прочитається.
        let mut value = vec![0; 1024];
        let (mut size, mut kind) = (value.len() as u32, DEVPROPTYPE::default());
        // SAFETY: `size` - справжній розмір буфера, який живе довше за виклик.
        let result = unsafe {
            CM_Get_DevNode_PropertyW(node, key, &mut kind, Some(value.as_mut_ptr()), &mut size, 0)
        };
        value.truncate(size as usize);
        (result == CR_SUCCESS).then_some((kind, value))
    }

    fn text(bytes: &[u8]) -> Option<String> {
        let (pairs, _) = bytes.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|p| u16::from_le_bytes(*p)).collect();
        let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
        String::from_utf16(&units[..end]).ok()
    }

    /// На процесорі: він є завжди, а пристроїв власника тест не торкається.
    #[test]
    fn windows_gives_names() {
        const PROCESSOR: GUID = GUID::from_u128(0x50127dc3_0f36_415e_a6cc_4cb3be910b65);
        let all = all(&PROCESSOR);
        assert!(all.iter().any(|k| k.name.len() > 3), "{all:?}");
        assert!(all.iter().all(|k| k.battery.is_none()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, connected: bool, battery: Option<u8>) -> Known {
        Known {
            name: name.into(),
            connected,
            battery,
        }
    }

    #[test]
    fn takes_the_connected_one() {
        let all = [
            known("AULA-S75Pro-1", false, Some(20)),
            known("AULA-S75Pro-2", true, None),
            known("aula-s75pro-3", true, Some(130)),
            known("Headphones", true, Some(5)),
        ];
        let found = |list, names| pick(list, names).map(|n| n.battery);
        assert_eq!(found(&all, &["S75"]), Some(Some(100)));
        assert_eq!(found(&all[..2], &["S75"]), Some(None));
        assert_eq!(found(&all[..1], &["S75"]), None);
        assert_eq!(found(&all, &["DeathAdder"]), None);
    }
}
