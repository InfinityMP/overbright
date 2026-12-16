//! Overbright's controller layer (ARCHITECTURE.md "Layers"): the device side of the gamepads and joysticks. It reads
//! the real controllers (gilrs, XInput, the scripted pad), keeps the hot-plug list, and writes force feedback and
//! rumble back (evdev, DirectInput, the PlayStation pads' HID reports). The native model they feed (the action
//! masks, the driving and menu inputs, the force-feedback model) is `ob_sim::pad`; this crate sits above it.

pub mod pad {
    pub mod ff_out;
    pub mod hid_rumble;
    pub mod host;
    pub mod worker;
    pub mod xinput;
}

#[cfg(test)]
mod tests {
    use ob_sim::pad::{PadMap, act, driving};

    #[test]
    fn modern_map_reads_triggers_as_exact_pedals() {
        let caps = crate::pad::host::Layout::Modern.caps(0x045E, 0x0B12);
        let m = PadMap::modern(&caps);
        let mut p = ob_settings::pad::extras::PadInputs::default();
        let rest = m.poll(&caps, &crate::pad::host::Layout::Modern.state(&p));
        let d = driving(0, Some(&rest), false);
        assert_eq!((d.steer.abs(), d.throttle, d.brake), (0.0, 0.0, 0.0));
        p.triggers = [0.0, 1.0];
        p.sticks[0] = -1.0;
        let r = m.poll(&caps, &crate::pad::host::Layout::Modern.state(&p));
        let d = driving(0, Some(&r), false);
        assert_eq!((d.steer, d.throttle, d.brake), (1.0, 1.0, 0.0));
        p.triggers = [0.5, 0.0];
        p.sticks[0] = 1.0;
        let r = m.poll(&caps, &crate::pad::host::Layout::Modern.state(&p));
        let d = driving(0, Some(&r), false);
        assert_eq!(d.steer, -1.0);
        assert!((d.brake - 0.5).abs() < 0.01);
        // Start pauses, South is nitrous, the d-pad up engages.
        p = ob_settings::pad::extras::PadInputs::default();
        p.buttons[crate::pad::host::Btn::Start as usize] = true;
        p.buttons[crate::pad::host::Btn::South as usize] = true;
        p.buttons[crate::pad::host::Btn::Up as usize] = true;
        let r = m.poll(&caps, &crate::pad::host::Layout::Modern.state(&p));
        assert!(
            r.held(act::PAUSE)
                && r.held(act::NITROUS)
                && r.held(act::ENGAGE)
                && r.held(act::MENU_SELECT)
                && r.held(act::MENU_UP)
        );
    }
}
