use config_lib::{Switch, Windows};
use core_lib::Modifier;
use core_lib::binds::{
    ExecBind, ExecBindBehavior, Mod, generate_transfer_socat, is_modifier_keysym,
};
use core_lib::transfer::{CloseSwitch, ExternalTransferType, OpenSwitch};

#[must_use]
pub fn generate_open_keybinds(windows: &Windows) -> Vec<ExecBind> {
    let mut binds = Vec::new();

    if let Some(overview) = &windows.overview {
        binds.push(generate_overview_keybind(
            overview.key.clone(),
            overview.modifier,
        ));
    }

    let switches: Vec<(&Switch, bool)> = [(&windows.switch, false), (&windows.switch_2, true)]
        .into_iter()
        .filter_map(|(switch, second)| switch.as_ref().map(|switch| (switch, second)))
        .collect();

    for (index, &(switch, second)) in switches.iter().enumerate() {
        // `<modifier> + grave` is only a reverse shorthand. Hyprland runs every bind matching a
        // combo, so skip it where a switcher uses grave as its key or an earlier one added it.
        let grave_taken = switches.iter().any(|(other, _)| {
            other.modifier == switch.modifier && other.key.eq_ignore_ascii_case("grave")
        });
        let grave_done = switches[..index]
            .iter()
            .any(|(other, _)| other.modifier == switch.modifier);
        binds.extend(open_binds(switch, second, !grave_taken && !grave_done));
    }

    // Close binds go per modifier and per key, not per switcher: `CloseSwitch` reaches
    // whichever switcher is open, and duplicate binds would each fire.
    let mut modifiers: Vec<Modifier> = Vec::new();
    let mut keys: Vec<&str> = Vec::new();
    for (switch, _) in &switches {
        if !modifiers.contains(&switch.modifier) {
            modifiers.push(switch.modifier);
        }
        if !keys.iter().any(|key| key.eq_ignore_ascii_case(&switch.key)) {
            keys.push(&switch.key);
        }
    }
    for modifier in modifiers {
        binds.extend(modifier_release_binds(modifier));
    }
    for key in keys {
        binds.push(key_release_bind(key, &switches));
    }

    binds
}

/// The binds that open (and step through) one switcher; `second` picks `switch_2`.
fn open_binds(switch: &Switch, second: bool, grave_reverse: bool) -> Vec<ExecBind> {
    let name = if second { "Switch 2" } else { "Switch" };
    let open = |reverse| {
        generate_transfer_socat(&ExternalTransferType::OpenSwitch(OpenSwitch {
            reverse,
            second,
        }))
    };
    let mut binds = vec![ExecBind {
        mods: vec![switch.modifier.into()],
        key: switch.key.clone(),
        exec: open(false),
        behavior: ExecBindBehavior::Repeating,
        desc: format!("Open {name} with {} + {}", switch.modifier, switch.key),
    }];
    if grave_reverse {
        binds.push(ExecBind {
            mods: vec![switch.modifier.into()],
            key: Box::from("grave"),
            exec: open(true),
            behavior: ExecBindBehavior::Repeating,
            desc: format!("Open {name} (reverse) with {} + `", switch.modifier),
        });
    }
    binds.push(ExecBind {
        mods: vec![switch.modifier.into(), Mod::Shift],
        key: switch.key.clone(),
        exec: open(true),
        behavior: ExecBindBehavior::Repeating,
        desc: format!(
            "Open {name} (reverse) with {} + shift + {}",
            switch.modifier, switch.key
        ),
    });
    binds
}

fn close_switch_exec() -> String {
    generate_transfer_socat(&ExternalTransferType::CloseSwitch(CloseSwitch {
        switch: true,
    }))
}

/// Close (and switch) when either side of the modifier goes up.
fn modifier_release_binds(modifier: Modifier) -> Vec<ExecBind> {
    [modifier.to_keysym_l(), modifier.to_keysym_r()]
        .into_iter()
        .map(|key| ExecBind {
            mods: vec![],
            key: key.into(),
            exec: close_switch_exec(),
            // The modifier mask at release can differ from the mask at press
            // (e.g. Tab was already held before Alt). Match the keysym instead.
            behavior: ExecBindBehavior::TransparentReleaseIgnoringMods {
                unless_keys_down: vec![],
            },
            desc: format!("Close Switch on {key} release"),
        })
        .collect()
}

/// Close on release of a switcher key once no modifier of a switcher on that key is held;
/// two switchers can share a key with different modifiers, so check all of them.
fn key_release_bind(key: &str, switches: &[(&Switch, bool)]) -> ExecBind {
    let mut held = Vec::new();
    for (switch, _) in switches {
        if !switch.key.eq_ignore_ascii_case(key) {
            continue;
        }
        for keysym in [switch.modifier.to_keysym_l(), switch.modifier.to_keysym_r()] {
            if !held.contains(&keysym) {
                held.push(keysym);
            }
        }
    }
    ExecBind {
        mods: vec![],
        key: key.into(),
        exec: close_switch_exec(),
        desc: format!("Close Switch on {key} release if {} are up", held.join(", ")),
        behavior: ExecBindBehavior::TransparentReleaseIgnoringMods {
            unless_keys_down: held,
        },
    }
}

fn generate_overview_keybind(key: Box<str>, modifier: Option<core_lib::Modifier>) -> ExecBind {
    ExecBind {
        mods: modifier.map_or_else(Vec::new, |modifier| vec![modifier.into()]),
        behavior: if is_modifier_keysym(&key) {
            ExecBindBehavior::Release
        } else {
            ExecBindBehavior::PressOnce
        },
        desc: if let Some(modifier) = modifier {
            format!("Open Overview with {modifier} + {key}")
        } else {
            format!("Open Overview with {key}")
        },
        key,
        exec: generate_transfer_socat(&ExternalTransferType::OpenOverview),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use config_lib::Switch;
    use core_lib::Modifier;

    #[test]
    fn modifier_release_binds_ignore_modifiers() {
        let mut windows = Windows::default();
        windows.switch = Some(Switch::default());
        let switch = windows.switch.as_mut().unwrap();
        switch.modifier = Modifier::Alt;
        switch.key = "Tab".into();

        let binds = generate_open_keybinds(&windows);
        for key in ["Alt_L", "Alt_R"] {
            let bind = binds.iter().find(|bind| bind.key.as_ref() == key).unwrap();
            assert_eq!(
                bind.behavior,
                ExecBindBehavior::TransparentReleaseIgnoringMods {
                    unless_keys_down: vec![]
                }
            );
            assert!(bind.mods.is_empty());
        }

        let open = binds
            .iter()
            .find(|bind| bind.key.as_ref() == "Tab" && bind.behavior == ExecBindBehavior::Repeating)
            .unwrap();
        assert_eq!(open.mods, [Mod::Alt]);
        assert!(binds.iter().any(|bind| {
            bind.key.as_ref() == "Tab"
                && bind.mods == [Mod::Alt, Mod::Shift]
                && bind.behavior == ExecBindBehavior::Repeating
        }));

        let tab_release = binds
            .iter()
            .find(|bind| {
                bind.key.as_ref() == "Tab"
                    && matches!(
                        bind.behavior,
                        ExecBindBehavior::TransparentReleaseIgnoringMods { .. }
                    )
            })
            .unwrap();
        assert_eq!(
            tab_release.behavior,
            ExecBindBehavior::TransparentReleaseIgnoringMods {
                unless_keys_down: vec!["Alt_L", "Alt_R"]
            }
        );
        assert!(
            !binds
                .iter()
                .any(|bind| { matches!(bind.key.as_ref(), "Shift_L" | "Shift_R") })
        );
    }

    #[test]
    fn ordinary_overview_keys_are_press_once_with_or_without_a_modifier() {
        let overview_bind = generate_overview_keybind("Tab".into(), Some(Modifier::Alt));
        assert_eq!(overview_bind.behavior, ExecBindBehavior::PressOnce);
        assert_eq!(overview_bind.mods, [Mod::Alt]);
        assert_eq!(overview_bind.key.as_ref(), "Tab");

        let overview_bind = generate_overview_keybind("Tab".into(), None);
        assert_eq!(overview_bind.behavior, ExecBindBehavior::PressOnce);
        assert!(overview_bind.mods.is_empty());
    }

    #[test]
    fn two_switchers_on_tab_share_one_key_release_that_checks_both_modifiers() {
        let mut windows = Windows::default();
        let mut first = Switch::default();
        first.modifier = Modifier::Super;
        first.key = "Tab".into();
        let mut second = Switch::default();
        second.modifier = Modifier::Alt;
        second.key = "Tab".into();
        windows.switch = Some(first);
        windows.switch_2 = Some(second);

        let binds = generate_open_keybinds(&windows);
        let tab_releases: Vec<_> = binds
            .iter()
            .filter(|bind| bind.key.as_ref() == "Tab" && bind.mods.is_empty())
            .collect();
        assert_eq!(tab_releases.len(), 1);
        assert_eq!(
            tab_releases[0].behavior,
            ExecBindBehavior::TransparentReleaseIgnoringMods {
                unless_keys_down: vec!["Super_L", "Super_R", "Alt_L", "Alt_R"]
            }
        );

        let alt_open = binds
            .iter()
            .find(|bind| bind.key.as_ref() == "Tab" && bind.mods == [Mod::Alt])
            .unwrap();
        assert!(alt_open.exec.contains(r#""second":true"#));
        let super_open = binds
            .iter()
            .find(|bind| bind.key.as_ref() == "Tab" && bind.mods == [Mod::Super])
            .unwrap();
        assert!(super_open.exec.contains(r#""second":false"#));
        for key in ["Super_L", "Super_R", "Alt_L", "Alt_R"] {
            assert_eq!(binds.iter().filter(|bind| bind.key.as_ref() == key).count(), 1);
        }
    }
}
