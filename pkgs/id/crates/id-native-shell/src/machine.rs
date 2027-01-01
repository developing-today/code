//! Native presentation of the local console, separate from peer world sessions.

use std::num::NonZeroU8;
use std::sync::{Mutex, PoisonError};

use anyhow::{Result, bail};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::cartridges::{Frame, Session};

#[derive(Resource)]
struct Machine(Mutex<Session>);

#[derive(Resource)]
struct DisplayImage(Handle<Image>);

#[derive(Component)]
struct Caption;

fn texture(frame: &Frame) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: u32::try_from(frame.width).unwrap_or_default(),
            height: u32::try_from(frame.height).unwrap_or_default(),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        frame.pixels.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::nearest();
    image
}

fn setup(
    mut commands: Commands<'_, '_>,
    game: Res<'_, Machine>,
    mut images: ResMut<'_, Assets<Image>>,
) {
    let game = game.0.lock().unwrap_or_else(PoisonError::into_inner);
    let image = images.add(texture(&game.frame));
    commands.spawn(Camera2d);
    commands.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceEvenly,
            ..default()
        },
        children![
            Text::new(game.title.clone()),
            (
                ImageNode::new(image.clone()),
                Node {
                    height: Val::Percent(74.0),
                    max_width: Val::Percent(100.0),
                    ..default()
                },
            ),
            (Text::new(game.status()), Caption),
        ],
    ));
    commands.insert_resource(DisplayImage(image));
}

fn play(
    game: Res<'_, Machine>,
    display: Res<'_, DisplayImage>,
    mut images: ResMut<'_, Assets<Image>>,
    mut caption: Query<'_, '_, &mut Text, With<Caption>>,
    mut keys: MessageReader<'_, '_, KeyboardInput>,
    mut exit: MessageWriter<'_, AppExit>,
) {
    let mut game = game.0.lock().unwrap_or_else(PoisonError::into_inner);
    let mut buttons = Vec::new();
    let mut control = None;
    for key in keys.read().filter(|key| key.state == ButtonState::Pressed) {
        match key.key_code {
            KeyCode::Escape => {
                exit.write(AppExit::Success);
                return;
            }
            KeyCode::F2 => control = Some("pause"),
            KeyCode::F3 => control = Some("step"),
            KeyCode::F5 => control = Some("save"),
            KeyCode::F8 => control = Some("restore"),
            KeyCode::F9 => control = Some("reset"),
            KeyCode::ArrowLeft => buttons.push("ArrowLeft".into()),
            KeyCode::ArrowRight => buttons.push("ArrowRight".into()),
            KeyCode::ArrowUp => buttons.push("ArrowUp".into()),
            KeyCode::ArrowDown => buttons.push("ArrowDown".into()),
            KeyCode::Enter => buttons.push("Enter".into()),
            KeyCode::Backspace => buttons.push("Backspace".into()),
            _ => {
                if let Some(text) = &key.text {
                    buttons.extend(
                        text.chars()
                            .filter(|c| !c.is_control())
                            .map(|c| c.to_string()),
                    );
                }
            }
        }
    }
    if let Err(error) = game.tick(&buttons, control) {
        eprintln!("Cartridge stopped: {error:#}");
        exit.write(AppExit::Error(NonZeroU8::MIN));
        return;
    }
    if let Some(mut image) = images.get_mut(&display.0) {
        *image = texture(&game.frame);
    }
    for mut text in &mut caption {
        **text = game.status();
    }
}

pub fn present(game: Session) -> Result<()> {
    let result = App::new()
        .add_plugins(DefaultPlugins)
        .insert_resource(Machine(Mutex::new(game)))
        .insert_resource(Time::<Fixed>::from_hz(60.0))
        .add_systems(Startup, setup)
        .add_systems(FixedUpdate, play)
        .run();
    if !matches!(result, AppExit::Success) {
        bail!("native cartridge presenter failed");
    }
    Ok(())
}

#[test]
fn all_cartridges_mount_the_live_texture_and_caption() -> Result<()> {
    use anyhow::Context;

    super::cartridges::exercise_all(|game| {
        let title = game.title.clone();
        let status = game.status();
        let pixels = game.frame.pixels.clone();
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(Machine(Mutex::new(game)))
            .add_systems(Startup, setup);
        app.update();

        let world = app.world_mut();
        let mut images = world.query::<&ImageNode>();
        let visible: Vec<_> = images.iter(world).collect();
        assert_eq!(visible.len(), 1);
        let handle = visible[0].image.clone();
        let assets = world.resource::<Assets<Image>>();
        let texture = assets
            .get(&handle)
            .context("missing presented cartridge image")?;
        assert_eq!(texture.data.as_deref(), Some(pixels.as_slice()));
        let mut texts = world.query::<&Text>();
        assert!(texts.iter(world).any(|text| text.0 == title));
        assert!(texts.iter(world).any(|text| text.0 == status));
        Ok(())
    })
}
