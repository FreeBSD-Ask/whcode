//! 可聚焦分隔条控件（z.M.072）：自研原生 iced Widget。
//!
//! 对齐上游分隔条语义：可聚焦（点击聚焦并清除其他输入控件焦点；点击别处或窗口失焦
//! 即取消聚焦）、聚焦时 ←/→ 每次 16px、Home 最小、End 最大；悬停／聚焦／拖拽时绘制
//! 2px 宽主题边框色细条，光标为水平调整（`ResizingHorizontally`）。
//!
//! 拖拽状态机（按下记基准、移动按差值夹紧、释放持久化）由 `State` 与拖拽期订阅完成；
//! 本控件只负责焦点、键盘与指针按下事件。Tab 仍是视图切换（既有约定），聚焦入口为点击。

use iced::advanced::widget::{Id, Operation, Tree, operation, tree};
use iced::advanced::{Clipboard, Layout, Shell, layout, mouse, renderer};
use iced::keyboard::{Key, key};
use iced::{Border, Color, Element, Event, Length, Rectangle, Size};
use iced::{keyboard, window};

use crate::{Message, RESIZE_HANDLE_WIDTH, ResizeTarget};

/// 分隔条的稳定控件 ID（`operation::focus` 的目标；两侧各一个）。
#[must_use]
pub(crate) const fn handle_id(target: ResizeTarget) -> Id {
    Id::new(match target {
        ResizeTarget::Sidebar => "whcode-resize-sidebar",
        ResizeTarget::SidePane => "whcode-resize-side-pane",
    })
}

/// 分隔条控件：4px 宽、填满高度；样式由主题颜色与焦点／悬停／拖拽态决定。
pub(crate) struct ResizeHandle {
    target: ResizeTarget,
    /// 是否正在拖拽（视图按状态传入；拖拽期间指针离开也保持高亮）。
    dragging: bool,
    /// 细条颜色（主题 `border_hover`，由视图计算传入）。
    color: Color,
}

impl ResizeHandle {
    /// 构造分隔条控件。
    #[must_use]
    pub(crate) const fn new(target: ResizeTarget, dragging: bool, color: Color) -> Self {
        Self {
            target,
            dragging,
            color,
        }
    }
}

/// 控件的焦点状态（`operation::focusable` 读写的就是它）。
#[derive(Debug, Default)]
struct FocusState {
    focused: bool,
}

impl operation::Focusable for FocusState {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

impl<Theme, Renderer> iced::advanced::Widget<Message, Theme, Renderer> for ResizeHandle
where
    Renderer: iced::advanced::Renderer,
{
    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fixed(RESIZE_HANDLE_WIDTH),
            height: Length::Fill,
        }
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = <Self as iced::advanced::Widget<Message, Theme, Renderer>>::size(self);
        layout::atomic(limits, size.width, size.height)
    }

    fn tag(&self) -> tree::Tag {
        // 有状态控件必须声明与 `state()` 同型的标签：默认标签是“无状态”，
        // 视图结构变化（如主菜单覆盖层包住整壳）后树按位对齐时会把本控件的节点
        // 复用给无状态控件，`update` 里 downcast 焦点状态即 panic（真机复现）。
        tree::Tag::of::<FocusState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(FocusState::default())
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<FocusState>();
        let active = self.dragging || state.focused || cursor.is_over(bounds);
        if !active || bounds.height <= 8.0 {
            return;
        }
        // 细条：2px 宽、上下各留 4px（上游分隔条的圆角细条视觉）。
        let bar = Rectangle {
            x: bounds.x + (bounds.width - 2.0) / 2.0,
            y: bounds.y + 4.0,
            width: 2.0,
            height: bounds.height - 8.0,
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds: bar,
                border: Border {
                    radius: iced::border::radius(1.0),
                    ..Border::default()
                },
                ..renderer::Quad::default()
            },
            self.color,
        );
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<FocusState>();
        operation.focusable(Some(&handle_id(self.target)), layout.bounds(), state);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<FocusState>();
        let bounds = layout.bounds();
        match event {
            Event::Window(window::Event::Unfocused) => {
                state.focused = false;
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if cursor.is_over(bounds) {
                    state.focused = true;
                    shell.publish(Message::ResizeFocus(self.target));
                    shell.publish(Message::ResizeStart(self.target));
                    shell.capture_event();
                } else {
                    // 点击别处即失焦（iced 无全局焦点所有者，由本控件自管）。
                    state.focused = false;
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) if state.focused => {
                match key {
                    Key::Named(key::Named::ArrowLeft) => {
                        shell.publish(Message::ResizeStep(self.target, -1));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::ArrowRight) => {
                        shell.publish(Message::ResizeStep(self.target, 1));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::Home) => {
                        shell.publish(Message::ResizeExtreme(self.target, false));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::End) => {
                        shell.publish(Message::ResizeExtreme(self.target, true));
                        shell.capture_event();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if self.dragging || cursor.is_over(layout.bounds()) {
            mouse::Interaction::ResizingHorizontally
        } else {
            mouse::Interaction::None
        }
    }
}

impl<'a, Theme, Renderer> From<ResizeHandle> for Element<'a, Message, Theme, Renderer>
where
    Theme: 'a,
    Renderer: 'a + iced::advanced::Renderer,
{
    fn from(handle: ResizeHandle) -> Element<'a, Message, Theme, Renderer> {
        Element::new(handle)
    }
}
