//! Prototype data: what an object does when it is clicked, hovered, after a
//! delay or on a key, and the animated transition that goes with it.

use creativity_core::NodeId;
use serde::{Deserialize, Serialize};

/// What starts an interaction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Trigger {
    /// A click or a tap.
    Click,
    /// The pointer goes onto the object.
    PointerEnter,
    /// The pointer leaves the object.
    PointerLeave,
    /// Some time after the object's screen appears.
    AfterDelay { secs: f32 },
    /// A key goes down while the object's screen is shown (`E`, `Space`, `Escape`…).
    Key { key: String },
}

/// What an interaction does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Action {
    /// Show another screen instead of this one.
    Navigate { to: NodeId },
    /// Return to the screen shown before, with the transition reversed.
    Back,
    /// Show a screen on top of this one.
    OpenOverlay { to: NodeId },
    /// Close the overlay on top.
    CloseOverlay,
    /// Show the object if hidden, hide it if shown.
    Toggle { target: NodeId },
}

/// The side a screen comes in from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Right, Edge::Left, Edge::Bottom, Edge::Top];
    pub fn opposite(self) -> Edge {
        match self {
            Edge::Left => Edge::Right,
            Edge::Right => Edge::Left,
            Edge::Top => Edge::Bottom,
            Edge::Bottom => Edge::Top,
        }
    }
}

/// How the change looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Motion {
    Instant,
    /// The new screen fades in.
    #[default]
    Dissolve,
    /// The new screen slides in over the old one.
    SlideIn { from: Edge },
    /// The new screen pushes the old one out.
    Push { from: Edge },
    /// Objects with the same name in both screens move and change into their
    /// new place, size and colour; the rest fade.
    SmartAnimate,
}

/// The curve of a transition, as Roblox names them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Easing {
    Linear,
    EaseIn,
    #[default]
    EaseOut,
    EaseInOut,
    /// Overshoots a little and settles.
    Back,
    Bounce,
    Elastic,
}

impl Easing {
    pub const ALL: [Easing; 7] = [Easing::EaseOut, Easing::EaseIn, Easing::EaseInOut, Easing::Linear, Easing::Back, Easing::Bounce, Easing::Elastic];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub motion: Motion,
    pub secs: f32,
    pub easing: Easing,
}

impl Default for Transition {
    fn default() -> Self {
        Self { motion: Motion::Dissolve, secs: 0.3, easing: Easing::EaseOut }
    }
}

/// One thing an object does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Interaction {
    pub node: NodeId,
    pub trigger: Trigger,
    pub action: Action,
    #[serde(default)]
    pub transition: Transition,
}
