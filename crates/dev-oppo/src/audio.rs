//! Звук Windows: під'єднання навушників через їхній аудіодрайвер та основний вихід. Навушникам
//! звідси не йде жодної команди протоколу OPPO. Спосіб узято з Enco Widget власника.

#![allow(non_snake_case)]

use std::collections::BTreeSet;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::core::{
    GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR, Result, interface,
};

const ANY_STATE: DEVICE_STATE = DEVICE_STATE(0xF);
/// KSPROPSETID_BtAudio.
const BT_AUDIO: GUID = GUID::from_u128(0x7FA06C40_B8F6_4C7E_8556_E8C33A12E54D);
const RECONNECT: u32 = 0;
const DISCONNECT: u32 = 1;
const KSPROPERTY_TYPE_GET: u32 = 1;
const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0),
    pid: 14,
};
const POLICY_CONFIG: GUID = GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9);

/// Недокументований інтерфейс, яким користується сама панель звуку Windows.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn Unused0(&self) -> HRESULT;
    fn Unused1(&self) -> HRESULT;
    fn Unused2(&self) -> HRESULT;
    fn Unused3(&self) -> HRESULT;
    fn Unused4(&self) -> HRESULT;
    fn Unused5(&self) -> HRESULT;
    fn Unused6(&self) -> HRESULT;
    fn Unused7(&self) -> HRESULT;
    fn Unused8(&self) -> HRESULT;
    fn Unused9(&self) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: i32) -> HRESULT;
}

/// Спарений пристрій Bluetooth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub address: u64,
    pub name: String,
}

struct Endpoint {
    id: String,
    filter_id: String,
    active: bool,
}

pub struct Audio(IMMDeviceEnumerator);

/// Копіює рядок, який виділила Windows, і звільняє його пам'ять.
unsafe fn take(text: PWSTR) -> String {
    // SAFETY: рядок щойно повернула Windows, і більше ним ніхто не користується.
    unsafe {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as _));
        copy
    }
}

/// Чи належить аудіопристрій саме цим навушникам: за адресою в драйвері або за назвою. Телефонна
/// частина адреси не має.
fn is_ours(device: &Paired, filter_id: &str, name: &str) -> bool {
    let filter = filter_id.to_lowercase();
    let mac = format!("{:012x}", device.address);
    let same_name =
        !device.name.is_empty() && name.to_lowercase().contains(&device.name.to_lowercase());
    filter.contains(r"\\?\bth") && (filter.contains(&mac) || same_name)
}

impl Audio {
    pub fn new() -> Result<Self> {
        // SAFETY: повторна ініціалізація COM у тому самому потоці дозволена.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Ok(Self(CoCreateInstance(
                &MMDeviceEnumerator,
                None,
                CLSCTX_ALL,
            )?))
        }
    }

    fn describe(item: &IMMDevice, device: &Paired) -> Result<Option<Endpoint>> {
        // SAFETY: звичайні виклики COM; рядки звільняє `take`.
        unsafe {
            let topology: IDeviceTopology = item.Activate(CLSCTX_ALL, None)?;
            let filter_id = take(topology.GetConnector(0)?.GetDeviceIdConnectedTo()?);
            let name = item
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&FRIENDLY_NAME)?
                .to_string();
            if !is_ours(device, &filter_id, &name) {
                return Ok(None);
            }
            Ok(Some(Endpoint {
                id: take(item.GetId()?),
                filter_id,
                active: item.GetState()? == DEVICE_STATE_ACTIVE,
            }))
        }
    }

    fn endpoints(&self, device: &Paired, flow: EDataFlow) -> Result<Vec<Endpoint>> {
        let mut found = Vec::new();
        // SAFETY: звичайні виклики COM.
        unsafe {
            let all = self.0.EnumAudioEndpoints(flow, ANY_STATE)?;
            for i in 0..all.GetCount()? {
                // Старі або вимкнені пристрої можуть не мати топології: їх пропускаємо.
                let one = all.Item(i).and_then(|item| Self::describe(&item, device));
                found.extend(one.ok().flatten());
            }
        }
        Ok(found)
    }

    pub fn is_connected(&self, device: &Paired) -> Result<bool> {
        Ok(self.endpoints(device, eRender)?.iter().any(|e| e.active))
    }

    pub fn request_connect(&self, device: &Paired) -> Result<()> {
        self.request(device, RECONNECT)
    }

    pub fn request_disconnect(&self, device: &Paired) -> Result<()> {
        self.request(device, DISCONNECT)
    }

    fn request(&self, device: &Paired, property: u32) -> Result<()> {
        let all = self.endpoints(device, eAll)?;
        let filters: BTreeSet<_> = all.into_iter().map(|e| e.filter_id).collect();
        for filter in filters {
            let mut request = KSIDENTIFIER::default();
            request.Anonymous.Anonymous.Set = BT_AUDIO;
            request.Anonymous.Anonymous.Id = property;
            request.Anonymous.Anonymous.Flags = KSPROPERTY_TYPE_GET;
            let mut returned = 0;
            // SAFETY: структура запиту живе довше за виклик, розмір відповідає їй.
            unsafe {
                // Телефонна й музична частини відповідають окремо, одна може відмовити.
                let _ = self
                    .0
                    .GetDevice(&HSTRING::from(filter))
                    .and_then(|filter| filter.Activate::<IKsControl>(CLSCTX_ALL, None))
                    .and_then(|control| {
                        let size = size_of::<KSIDENTIFIER>() as u32;
                        control.KsProperty(&request, size, std::ptr::null_mut(), 0, &mut returned)
                    });
            }
        }
        Ok(())
    }

    /// Чи є навушники основним виходом звуку.
    pub fn is_default(&self, device: &Paired) -> Result<bool> {
        // SAFETY: рядок звільняє `take`.
        let current = unsafe {
            take(
                self.0
                    .GetDefaultAudioEndpoint(eRender, eMultimedia)?
                    .GetId()?,
            )
        };
        Ok(self
            .endpoints(device, eRender)?
            .iter()
            .any(|e| e.id == current))
    }

    /// Робить навушники основним виходом для музики й дзвінків. `false`, якщо виходу ще немає.
    pub fn make_default(&self, device: &Paired) -> Result<bool> {
        let mut active = self.endpoints(device, eRender)?;
        active.retain(|e| e.active);
        // Музичний вихід (A2DP) кращий за телефонний (HFP, "bthhfenum").
        active.sort_by_key(|e| e.filter_id.to_lowercase().contains("bthhfenum"));
        let Some(best) = active.first() else {
            return Ok(false);
        };
        let id = HSTRING::from(&best.id);
        // SAFETY: рядок живе довше за виклики.
        unsafe {
            let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
            for role in [eConsole, eMultimedia, eCommunications] {
                policy
                    .SetDefaultEndpoint(PCWSTR(id.as_ptr()), role.0)
                    .ok()?;
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_endpoints_of_these_earbuds_are_touched() {
        let device = Paired {
            address: 0x0011_22AA_BBCC,
            name: "OPPO Enco Air2 Pro".into(),
        };
        let ours = |filter: &str, name: &str| is_ours(&device, filter, name);
        assert!(ours(r"{2}.\\?\bthenum#{0000110b}_001122AABBCC#sink", ""));
        assert!(ours(
            r"{2}.\\?\bthhfenum#bthhfpaudio#8",
            "Навушники (OPPO Enco Air2 Pro)"
        ));
        assert!(!ours(
            r"{2}.\\?\bthenum#{0000110b}_665544332211#sink",
            "Speaker"
        ));
        // Дротовий пристрій із такою самою назвою - не Bluetooth.
        assert!(!ours(r"{2}.\\?\hdaudio#1", "OPPO Enco Air2 Pro"));
        // Без назви не можна забрати всі Bluetooth-пристрої.
        let nameless = Paired {
            name: String::new(),
            ..device.clone()
        };
        assert!(!is_ours(&nameless, r"{2}.\\?\bthhfenum#1", "Будь-що"));
    }
}
