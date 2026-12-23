//! UI Automation para la ventana de Ajustes, para que el Narrador (y
//! cualquier lector de pantalla) vea sus controles.
//!
//! La ventana se dibuja a mano con Direct2D, así que no tiene controles de
//! Windows que UIA pueda leer. Cada vez que se dibuja guarda una foto de lo que
//! hay ([`Node`]: nombre, tipo, estado y rectángulo) en un [`Shared`]. Los
//! proveedores solo leen esa foto, así que da igual desde qué hilo los llame
//! UIA. Lo que el lector pide hacer (activar, alternar, desplegar, enfocar)
//! llega a la ventana como un mensaje [`WM_UIA_ACTION`] y se ejecuta en el
//! hilo de la UI, igual que un clic.

// Las constantes de UIA se llaman como en el SDK de Windows.
#![allow(non_upper_case_globals)]

use std::sync::{Arc, Mutex};

use windows::core::{implement, Error, IUnknown, Interface, Result, BSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::{BOOL, E_NOTIMPL, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::VT_I4;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Mensaje que piden los proveedores: `wparam` es el índice del nodo y
/// `lparam` uno de [`ACT`], [`FOCUS`] o [`COLLAPSE`].
pub const WM_UIA_ACTION: u32 = WM_APP + 0x41;
/// Activar: pulsar, alternar, desplegar o elegir.
pub const ACT: isize = 0;
pub const FOCUS: isize = 1;
pub const COLLAPSE: isize = 2;

/// Qué es un control para UIA.
#[derive(Debug, Clone, PartialEq)]
pub enum Role {
    Button,
    /// Interruptor (botón con patrón de alternancia), con su estado.
    Toggle(bool),
    /// Menú desplegable: valor elegido y si está abierto.
    Combo { value: String, expanded: bool },
    /// El buscador, con lo escrito.
    Edit(String),
    /// Página de la barra lateral, resultado de búsqueda u opción de un menú.
    ListItem { selected: bool },
    /// Posición de la isla.
    Radio { selected: bool },
    Text,
    Heading,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    pub help: String,
    pub role: Role,
    /// En px del área cliente.
    pub rect: RECT,
    pub enabled: bool,
    pub offscreen: bool,
}

#[derive(Default)]
pub struct Tree {
    /// HWND de la ventana (como entero: los HWND no son `Send`).
    pub hwnd: isize,
    pub nodes: Vec<Node>,
    pub focus: Option<usize>,
}

pub type Shared = Arc<Mutex<Tree>>;

impl Tree {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }
}

fn lock(tree: &Shared) -> std::sync::MutexGuard<'_, Tree> {
    tree.lock().unwrap_or_else(|e| e.into_inner())
}

/// "Nulo" para los métodos que devuelven una interfaz opcional.
fn none<T>() -> Result<T> {
    Err(Error::empty())
}

fn post(tree: &Shared, index: usize, kind: isize) -> Result<()> {
    let hwnd = lock(tree).hwnd();
    unsafe { PostMessageW(hwnd, WM_UIA_ACTION, WPARAM(index), LPARAM(kind)) }
}

fn element(tree: &Shared, index: usize) -> Result<IRawElementProviderFragment> {
    if index < lock(tree).nodes.len() {
        Ok(Element { tree: tree.clone(), index }.into())
    } else {
        none()
    }
}

fn root(tree: &Shared) -> IRawElementProviderFragmentRoot {
    Root { tree: tree.clone() }.into()
}

/// Proveedor raíz: la propia ventana (UIA saca nombre y tipo del HWND).
pub fn root_provider(tree: &Shared) -> IRawElementProviderSimple {
    Root { tree: tree.clone() }.into()
}

/// Avisa a los lectores de que el foco pasó al nodo `index`.
pub fn raise_focus(tree: &Shared, index: usize) {
    if !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    let provider: IRawElementProviderSimple = Element { tree: tree.clone(), index }.into();
    unsafe {
        let _ = UiaRaiseAutomationEvent(&provider, UIA_AutomationFocusChangedEventId);
    }
}

/// Avisa de que un interruptor cambió (el Narrador lee "activado"/"desactivado").
pub fn raise_toggled(tree: &Shared, index: usize, on: bool) {
    if !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    let provider: IRawElementProviderSimple = Element { tree: tree.clone(), index }.into();
    let state = |on: bool| VARIANT::from(if on { ToggleState_On.0 } else { ToggleState_Off.0 });
    unsafe {
        let _ = UiaRaiseAutomationPropertyChangedEvent(&provider, UIA_ToggleToggleStatePropertyId, &state(!on), &state(on));
    }
}

const OPTIONS: ProviderOptions = ProviderOptions(ProviderOptions_ServerSideProvider.0 | ProviderOptions_UseComThreading.0);

// ---------------------------------------------------------------------------

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root {
    tree: Shared,
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(OPTIONS)
    }

    fn GetPatternProvider(&self, _id: UIA_PATTERN_ID) -> Result<IUnknown> {
        none()
    }

    fn GetPropertyValue(&self, _id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        // Nombre, tipo y demás los pone el proveedor del HWND.
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        let hwnd = lock(&self.tree).hwnd();
        unsafe { UiaHostProviderFromHwnd(hwnd) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let n = lock(&self.tree).nodes.len();
        match direction {
            NavigateDirection_FirstChild if n > 0 => element(&self.tree, 0),
            NavigateDirection_LastChild if n > 0 => element(&self.tree, n - 1),
            _ => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        // La raíz alojada en un HWND no tiene id propio.
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(root(&self.tree))
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let found = {
            let tree = lock(&self.tree);
            let mut p = POINT { x: x as i32, y: y as i32 };
            unsafe {
                let _ = ScreenToClient(tree.hwnd(), &mut p);
            }
            let inside = |r: &RECT| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
            // El último que contiene el punto es el que está encima (menús).
            tree.nodes.iter().rposition(|n| !n.offscreen && inside(&n.rect))
        };
        match found {
            Some(i) => element(&self.tree, i),
            None => Ok(root(&self.tree).cast()?),
        }
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let focus = lock(&self.tree).focus;
        match focus {
            Some(i) => element(&self.tree, i),
            None => none(),
        }
    }
}

// ---------------------------------------------------------------------------

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IToggleProvider,
    IInvokeProvider,
    IValueProvider,
    IExpandCollapseProvider,
    ISelectionItemProvider
)]
struct Element {
    tree: Shared,
    index: usize,
}

impl Element_Impl {
    fn node(&self) -> Option<Node> {
        lock(&self.tree).nodes.get(self.index).cloned()
    }

    fn pattern<I: Interface>(&self) -> Result<IUnknown> {
        let me: I = Element { tree: self.tree.clone(), index: self.index }.into_interface();
        me.cast()
    }
}

/// `Element` → cualquiera de sus interfaces.
trait IntoInterface {
    fn into_interface<I: Interface>(self) -> I;
}

impl IntoInterface for Element {
    fn into_interface<I: Interface>(self) -> I {
        let unknown: IUnknown = self.into();
        unknown.cast().expect("Element implementa la interfaz")
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(OPTIONS)
    }

    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let Some(node) = self.node() else { return none() };
        match (&node.role, id) {
            (Role::Toggle(_), UIA_TogglePatternId) => self.pattern::<IToggleProvider>(),
            (Role::Button, UIA_InvokePatternId) => self.pattern::<IInvokeProvider>(),
            (Role::Combo { .. }, UIA_ExpandCollapsePatternId) => self.pattern::<IExpandCollapseProvider>(),
            (Role::Combo { .. } | Role::Edit(_), UIA_ValuePatternId) => self.pattern::<IValueProvider>(),
            (Role::ListItem { .. } | Role::Radio { .. }, UIA_SelectionItemPatternId) => {
                self.pattern::<ISelectionItemProvider>()
            }
            _ => none(),
        }
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let Some(node) = self.node() else { return Ok(VARIANT::default()) };
        let focus = lock(&self.tree).focus == Some(self.index);
        let control = match node.role {
            Role::Button | Role::Toggle(_) => UIA_ButtonControlTypeId,
            Role::Combo { .. } => UIA_ComboBoxControlTypeId,
            Role::Edit(_) => UIA_EditControlTypeId,
            Role::ListItem { .. } => UIA_ListItemControlTypeId,
            Role::Radio { .. } => UIA_RadioButtonControlTypeId,
            Role::Text | Role::Heading => UIA_TextControlTypeId,
        };
        let focusable = !matches!(node.role, Role::Text | Role::Heading) && node.enabled;
        Ok(match id {
            UIA_NamePropertyId => VARIANT::from(node.name.as_str()),
            UIA_HelpTextPropertyId if !node.help.is_empty() => VARIANT::from(node.help.as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(control.0),
            UIA_IsEnabledPropertyId => VARIANT::from(node.enabled),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(focusable),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(focus),
            UIA_IsOffscreenPropertyId => VARIANT::from(node.offscreen),
            UIA_HeadingLevelPropertyId if node.role == Role::Heading => VARIANT::from(HeadingLevel2.0),
            UIA_FrameworkIdPropertyId => VARIANT::from("Kyse"),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        none()
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        match direction {
            NavigateDirection_Parent => Ok(root(&self.tree).cast()?),
            NavigateDirection_NextSibling => element(&self.tree, self.index + 1),
            NavigateDirection_PreviousSibling if self.index > 0 => element(&self.tree, self.index - 1),
            _ => none(),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, 2);
            if array.is_null() {
                return none();
            }
            for (i, value) in [UiaAppendRuntimeId as i32, self.index as i32 + 1].iter().enumerate() {
                SafeArrayPutElement(array, &(i as i32), value as *const i32 as *const _)?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let tree = lock(&self.tree);
        let Some(node) = tree.nodes.get(self.index) else { return Ok(UiaRect::default()) };
        if node.offscreen {
            return Ok(UiaRect::default());
        }
        let mut origin = POINT::default();
        unsafe {
            let _ = ClientToScreen(tree.hwnd(), &mut origin);
        }
        let r = node.rect;
        Ok(UiaRect {
            left: (r.left + origin.x) as f64,
            top: (r.top + origin.y) as f64,
            width: (r.right - r.left) as f64,
            height: (r.bottom - r.top) as f64,
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        post(&self.tree, self.index, FOCUS)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(root(&self.tree))
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        post(&self.tree, self.index, ACT)
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(match self.node().map(|n| n.role) {
            Some(Role::Toggle(true)) => ToggleState_On,
            _ => ToggleState_Off,
        })
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        post(&self.tree, self.index, ACT)
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, _val: &PCWSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Value(&self) -> Result<BSTR> {
        Ok(match self.node().map(|n| n.role) {
            Some(Role::Combo { value, .. }) | Some(Role::Edit(value)) => BSTR::from(value.as_str()),
            _ => BSTR::new(),
        })
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(true.into())
    }
}

impl IExpandCollapseProvider_Impl for Element_Impl {
    fn Expand(&self) -> Result<()> {
        match self.node().map(|n| n.role) {
            Some(Role::Combo { expanded: false, .. }) => post(&self.tree, self.index, ACT),
            _ => Ok(()),
        }
    }

    fn Collapse(&self) -> Result<()> {
        post(&self.tree, self.index, COLLAPSE)
    }

    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        Ok(match self.node().map(|n| n.role) {
            Some(Role::Combo { expanded: true, .. }) => ExpandCollapseState_Expanded,
            _ => ExpandCollapseState_Collapsed,
        })
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        post(&self.tree, self.index, ACT)
    }

    fn AddToSelection(&self) -> Result<()> {
        post(&self.tree, self.index, ACT)
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn IsSelected(&self) -> Result<BOOL> {
        Ok(matches!(self.node().map(|n| n.role), Some(Role::ListItem { selected: true }) | Some(Role::Radio { selected: true })).into())
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        root(&self.tree).cast()
    }
}
