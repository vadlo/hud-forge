//! Common VGUI control presets shared by the canvas menu, toolbar and inspector.

#[derive(Debug, Clone, Copy)]
pub struct ControlPreset {
    pub label: &'static str,
    pub control_name: &'static str,
    pub default_name: &'static str,
    pub width: f32,
    pub height: f32,
}

pub const CONTROL_PRESETS: &[ControlPreset] = &[
    ControlPreset {
        label: "Панель",
        control_name: "EditablePanel",
        default_name: "NewPanel",
        width: 200.0,
        height: 100.0,
    },
    ControlPreset {
        label: "Метка",
        control_name: "CExLabel",
        default_name: "NewLabel",
        width: 140.0,
        height: 32.0,
    },
    ControlPreset {
        label: "Изображение",
        control_name: "ImagePanel",
        default_name: "NewImage",
        width: 64.0,
        height: 64.0,
    },
    ControlPreset {
        label: "Кнопка",
        control_name: "CExButton",
        default_name: "NewButton",
        width: 140.0,
        height: 32.0,
    },
    ControlPreset {
        label: "Кнопка-картинка",
        control_name: "CExImageButton",
        default_name: "NewImageButton",
        width: 140.0,
        height: 32.0,
    },
    ControlPreset {
        label: "HUD-картинка",
        control_name: "CTFImagePanel",
        default_name: "NewTFImage",
        width: 64.0,
        height: 64.0,
    },
    ControlPreset {
        label: "Иконка",
        control_name: "CIconPanel",
        default_name: "NewIcon",
        width: 32.0,
        height: 32.0,
    },
    ControlPreset {
        label: "Чекбокс",
        control_name: "CheckButton",
        default_name: "NewCheckButton",
        width: 140.0,
        height: 24.0,
    },
    ControlPreset {
        label: "Прогресс-бар",
        control_name: "ContinuousProgressBar",
        default_name: "NewProgressBar",
        width: 180.0,
        height: 18.0,
    },
    ControlPreset {
        label: "Поле ввода",
        control_name: "TextEntry",
        default_name: "NewTextEntry",
        width: 180.0,
        height: 28.0,
    },
    ControlPreset {
        label: "Список",
        control_name: "ComboBox",
        default_name: "NewComboBox",
        width: 180.0,
        height: 28.0,
    },
    ControlPreset {
        label: "Рамка",
        control_name: "Frame",
        default_name: "NewFrame",
        width: 220.0,
        height: 120.0,
    },
];
