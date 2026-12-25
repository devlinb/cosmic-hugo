// SPDX-License-Identifier: GPL-3.0

use crate::{app::Message, fl};
use cosmic::iced::advanced::layout::{self, Layout};
use cosmic::iced::advanced::overlay;
use cosmic::iced::advanced::renderer;
use cosmic::iced::advanced::widget::{Operation, Tree, Widget};
use cosmic::iced::advanced::{Clipboard, Shell};
use cosmic::iced::core::{Event, Length, Point, Rectangle, Size, keyboard, mouse};
use cosmic::widget::menu::{self, ItemHeight, ItemWidth, KeyBind};
use cosmic::{Apply, Element, Renderer, Theme};
use std::collections::HashMap;

/// Represents a Action that executes after clicking on the application Menu
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuAction {
    /// Select an existing Hugo project folder.
    OpenProject,
    /// Open the About [`ContextPage`] of the application
    About,
    /// Open the Settings [`ContextPage`] of the application
    Settings,
    /// Open a FileDialog to pick a new file to open
    OpenFile,
    /// Create a new empty file
    NewFile,
    /// Save the current file
    SaveFile,
    /// Undo
    Undo,
    /// Redo
    Redo,
    /// Cut selected text
    Cut,
    /// Copy selected text
    Copy,
    /// Paste from clipboard (smart paste: image or text)
    Paste,
    /// Select all text in the editor
    SelectAll,
    /// Paste image from clipboard
    PasteImage,
    /// Search
    Search,
    /// Close the current open popup dialog
    CloseCurrentDialog,
}

impl menu::action::MenuAction for MenuAction {
    type Message = crate::app::Message;

    fn message(&self) -> Self::Message {
        match self {
            MenuAction::OpenProject => Message::SelectProject,
            MenuAction::About => Message::MenuAction(MenuAction::About),
            MenuAction::Settings => Message::MenuAction(MenuAction::Settings),
            MenuAction::OpenFile => Message::MenuAction(MenuAction::OpenFile),
            MenuAction::NewFile => Message::MenuAction(MenuAction::NewFile),
            MenuAction::SaveFile => Message::MenuAction(MenuAction::SaveFile),
            MenuAction::Undo => Message::MenuAction(MenuAction::Undo),
            MenuAction::Redo => Message::MenuAction(MenuAction::Redo),
            MenuAction::Cut => Message::MenuAction(MenuAction::Cut),
            MenuAction::Copy => Message::MenuAction(MenuAction::Copy),
            MenuAction::Paste => Message::MenuAction(MenuAction::Paste),
            MenuAction::SelectAll => Message::MenuAction(MenuAction::SelectAll),
            MenuAction::PasteImage => Message::MenuAction(MenuAction::PasteImage),
            MenuAction::Search => Message::MenuAction(MenuAction::Search),
            MenuAction::CloseCurrentDialog => Message::MenuAction(MenuAction::CloseCurrentDialog),
        }
    }
}

pub fn menu_bar<'a>(
    key_binds: &HashMap<KeyBind, MenuAction>,
    project_open: bool,
) -> Element<'a, Message> {
    let file_items = vec![
        menu::Item::Button("Open Hugo project…".into(), None, MenuAction::OpenProject),
        menu::Item::Divider,
        menu::Item::Button(
            if project_open {
                "New post…".into()
            } else {
                fl!("new-file")
            },
            None,
            MenuAction::NewFile,
        ),
        menu::Item::Button(fl!("open-file"), None, MenuAction::OpenFile),
        menu::Item::Button(fl!("save-file"), None, MenuAction::SaveFile),
    ];
    let inner: Element<'a, Message> = menu::bar(vec![
        menu::Tree::with_children(
            menu::root(fl!("file")).apply(Element::from),
            menu::items(key_binds, file_items),
        ),
        menu::Tree::with_children(
            menu::root(fl!("edit")).apply(Element::from),
            menu::items(
                key_binds,
                vec![
                    menu::Item::Button(fl!("undo"), None, MenuAction::Undo),
                    menu::Item::Button(fl!("redo"), None, MenuAction::Redo),
                    menu::Item::Button(fl!("paste-image"), None, MenuAction::PasteImage),
                    menu::Item::Button(fl!("search"), None, MenuAction::Search),
                ],
            ),
        ),
        menu::Tree::with_children(
            menu::root(fl!("view")).apply(Element::from),
            menu::items(
                key_binds,
                vec![
                    menu::Item::Button(fl!("about"), None, MenuAction::About),
                    menu::Item::Button(fl!("settings"), None, MenuAction::Settings),
                ],
            ),
        ),
    ])
    .item_height(ItemHeight::Dynamic(40))
    .item_width(ItemWidth::Uniform(270))
    .spacing(4.0)
    .into();

    Element::new(AltMenuBar { inner })
}

pub fn editor_context_menu(has_selection: bool) -> Vec<menu::Tree<Message>> {
    use cosmic::iced::keyboard::Key;
    use cosmic::widget::menu::key_bind::Modifier;

    let mut key_binds = HashMap::new();
    let mut bind = |modifiers: Vec<Modifier>, ch: &str, action: MenuAction| {
        key_binds.insert(
            KeyBind {
                modifiers,
                key: Key::Character(ch.into()),
            },
            action,
        );
    };
    bind(vec![Modifier::Ctrl], "z", MenuAction::Undo);
    bind(vec![Modifier::Ctrl, Modifier::Shift], "z", MenuAction::Redo);
    bind(vec![Modifier::Ctrl], "x", MenuAction::Cut);
    bind(vec![Modifier::Ctrl], "c", MenuAction::Copy);
    bind(vec![Modifier::Ctrl], "v", MenuAction::Paste);
    bind(vec![Modifier::Ctrl], "a", MenuAction::SelectAll);

    let cut_item = if has_selection {
        menu::Item::Button(fl!("cut"), None, MenuAction::Cut)
    } else {
        menu::Item::ButtonDisabled(fl!("cut"), None, MenuAction::Cut)
    };
    let copy_item = if has_selection {
        menu::Item::Button(fl!("copy"), None, MenuAction::Copy)
    } else {
        menu::Item::ButtonDisabled(fl!("copy"), None, MenuAction::Copy)
    };

    menu::items(
        &key_binds,
        vec![
            menu::Item::Button(fl!("undo"), None, MenuAction::Undo),
            menu::Item::Button(fl!("redo"), None, MenuAction::Redo),
            menu::Item::Divider,
            cut_item,
            copy_item,
            menu::Item::Button(fl!("paste"), None, MenuAction::Paste),
            menu::Item::Divider,
            menu::Item::Button(fl!("select-all"), None, MenuAction::SelectAll),
        ],
    )
}

#[derive(Default)]
struct AltMenuState {
    alt_down_alone: bool,
}

/// Thin wrapper around libcosmic's `MenuBar` that lets a bare `Alt` tap
/// (or `Alt+F` / `Alt+E` / `Alt+V`) activate the menu bar.
struct AltMenuBar<'a> {
    inner: Element<'a, Message>,
}

impl<'a> AltMenuBar<'a> {
    fn root_center(layout: Layout<'_>, index: usize) -> Option<Point> {
        // MenuBar's layout children are the root items (`File`, `Edit`, `View`).
        let target = layout
            .children()
            .nth(index)
            .or_else(|| layout.children().next())?;
        Some(target.bounds().center())
    }
}

impl<'a> Widget<Message, Theme, Renderer> for AltMenuBar<'a> {
    fn tag(&self) -> cosmic::iced::advanced::widget::tree::Tag {
        cosmic::iced::advanced::widget::tree::Tag::of::<AltMenuState>()
    }

    fn state(&self) -> cosmic::iced::advanced::widget::tree::State {
        cosmic::iced::advanced::widget::tree::State::new(AltMenuState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.inner));
    }

    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.inner
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<AltMenuState>();
        let mut activate_root: Option<usize> = None;

        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                if matches!(key, keyboard::Key::Named(keyboard::key::Named::Alt))
                    && !modifiers.control()
                    && !modifiers.logo()
                    && !modifiers.shift()
                {
                    state.alt_down_alone = true;
                } else {
                    state.alt_down_alone = false;
                    if modifiers.alt() && !modifiers.control() && !modifiers.logo() {
                        if let keyboard::Key::Character(ch) = key {
                            match ch.to_ascii_lowercase().as_str() {
                                "f" => activate_root = Some(0),
                                "e" => activate_root = Some(1),
                                "v" => activate_root = Some(2),
                                _ => {}
                            }
                        }
                    }
                }
            }
            Event::Keyboard(keyboard::Event::KeyReleased { key, .. }) => {
                if matches!(key, keyboard::Key::Named(keyboard::key::Named::Alt))
                    && state.alt_down_alone
                {
                    state.alt_down_alone = false;
                    activate_root = Some(0);
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(_)) => {
                state.alt_down_alone = false;
            }
            _ => {}
        }

        if let Some(root_index) = activate_root {
            if let Some(center) = Self::root_center(layout, root_index) {
                let synthetic = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
                self.inner.as_widget_mut().update(
                    &mut tree.children[0],
                    &synthetic,
                    layout,
                    mouse::Cursor::Available(center),
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
                shell.capture_event();
                return;
            }
        }

        self.inner.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation<()>,
    ) {
        self.inner
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: cosmic::iced::Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.inner.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
