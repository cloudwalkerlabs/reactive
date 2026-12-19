#![cfg(target_os = "ios")]

use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new(
        "Component probe",
        ios_probe_widget::probe_button(),
        360.0,
        240.0,
    ));
}
