//! Tolkar Windows enhets-ID:n för klassisk Bluetooth.

/// Bluetooth-adressen och modellen för en Apple-enhets tjänst, annars None.
///
/// Exempel: `BTHENUM\{0000110b-…}_VID&0001004c_PID&2014\7&cc85acf&0&001122334455_C00000000`. Produkt-ID:t är samma
/// tal som modellen i Apples annonser, men med byten i omvänd ordning.
pub fn apple_model(instance_id: &str) -> Option<(String, u16)> {
    let id = instance_id.to_uppercase();
    let (_, rest) = id.split_once("_VID&0001004C_PID&")?;
    let (product, instance) = rest.split_once('\\')?;
    let model = u16::from_str_radix(product.get(..4)?, 16).ok()?.swap_bytes();
    let (address, _) = instance.rsplit('&').next()?.split_once('_')?;
    Some((address.to_owned(), model))
}

/// Adressen i en enhets eget ID, t.ex. `BTHENUM\DEV_001122334455\…`.
pub fn device_address(instance_id: &str) -> Option<&str> {
    instance_id.strip_prefix("BTHENUM\\DEV_")?.split('\\').next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_services_give_address_and_model() {
        let id =
            "BTHENUM\\{0000110b-0000-1000-8000-00805f9b34fb}_VID&0001004c_PID&2014\\7&cc85acf&0&001122334455_C00000000";
        assert_eq!(apple_model(id), Some(("001122334455".into(), 0x1420)));
        let device = "BTHENUM\\DEV_001122334455\\7&CC85ACF&0&BLUETOOTHDEVICE_001122334455";
        assert_eq!(device_address(device), Some("001122334455"));
    }

    #[test]
    fn other_ids_are_ignored() {
        for id in [
            "BTHENUM\\DEV_001122334455\\7&CC85ACF&0&BLUETOOTHDEVICE_001122334455",
            "BTHENUM\\{0000110b-0000-1000-8000-00805f9b34fb}_LOCALMFG&0002\\7&cc85acf&0&AABBCCDDEEFF_C00000000",
            "BTHENUM\\{0000110b}_VID&0001004c_PID&20",
            "BTHENUM\\{0000110b}_VID&0001004c_PID&åä\\x",
            "",
        ] {
            assert_eq!(apple_model(id), None, "{id}");
        }
        assert_eq!(device_address("BTHLE\\DEV_1\\x"), None);
    }
}
