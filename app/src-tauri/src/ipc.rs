use crate::commands;
use seamone_core::ipc::{EmptyArgs, TypedCommand, command};
use serde::Deserialize;
use std::any::TypeId;
use tauri::ipc::{InvokeBody, Request};
use tauri::{Builder, Runtime, WebviewWindow};

pub(super) fn requires_arguments<C: TypedCommand>() -> bool
where
    C::Args: 'static,
{
    TypeId::of::<C::Args>() != TypeId::of::<EmptyArgs>()
}

fn read_arguments<C: TypedCommand>(body: &InvokeBody) -> Result<C::Args, String>
where
    C::Args: 'static,
{
    let blank = serde_json::Value::Object(serde_json::Map::new());
    let body = if !requires_arguments::<C>() {
        &blank
    } else if let InvokeBody::Json(body @ serde_json::Value::Object(_)) = body {
        body
    } else {
        return Err(format!(
            "invalid args for command `{}`: expected a JSON object",
            C::NAME
        ));
    };
    C::Args::deserialize(body)
        .map_err(|error| format!("invalid args for command `{}`: {error}", C::NAME))
}

macro_rules! wrap_command {
    ($(#[$attribute:meta])* $command:ident => $handler:ident) => {
        $(#[$attribute])*
        #[tauri::command]
        async fn $handler<R: Runtime>(
            window: WebviewWindow<R>,
            request: Request<'_>,
        ) -> Result<<command::$command as TypedCommand>::Reply, String> {
            let args = read_arguments::<command::$command>(request.body())?;
            commands::trusted::<command::$command, R>(&window)?;
            commands::$handler(window, args).await
        }
    };
}

macro_rules! host_commands {
    (shared { $($shared:ident => $handler:ident: $args:ty, $reply:ty;)* }
     desktop_capture { $($capture:ident => $capture_handler:ident: $capture_args:ty, $capture_reply:ty;)* }) => {
        $(wrap_command!($shared => $handler);)*
        $(wrap_command!(#[cfg(native_capture)] $capture => $capture_handler);)*

        pub(super) fn register_commands<R: Runtime>(builder: Builder<R>) -> Builder<R> {
            builder.invoke_handler(tauri::generate_handler![
                $($handler,)*
                $(#[cfg(native_capture)] $capture_handler,)*
            ])
        }
    };
}

seamone_core::with_ipc_commands!(host_commands);
