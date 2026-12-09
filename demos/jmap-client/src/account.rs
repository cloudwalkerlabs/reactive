use std::{cell::Cell, path::PathBuf, rc::Rc};

use reactive::prelude::*;

use crate::{
    Folder, Mail,
    config::{self, ConnectionConfig, Store},
    jmap::{Error, Reader},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Starting,
    Setup,
    Mail,
}

#[derive(Clone)]
enum Action {
    Restore,
    Connect(ConnectionConfig),
    Forget,
}

#[derive(Clone)]
struct Request {
    sequence: u64,
    action: Action,
    directory: Result<PathBuf, Error>,
    store: Option<Store>,
}

#[derive(Clone)]
enum Outcome {
    Setup,
    Connected(Reader, Vec<Folder>),
    Failed(Error, Option<String>),
}

#[derive(Clone)]
struct Response {
    store: Option<Store>,
    outcome: Outcome,
}

impl Request {
    async fn execute(self) -> Response {
        let store = match self.store {
            Some(store) => Ok(store),
            None => match self.directory {
                Ok(directory) => Store::open(&directory).await,
                Err(error) => Err(error),
            },
        };
        match store {
            Ok(store) => Response {
                outcome: perform(&store, self.action).await,
                store: Some(store),
            },
            Err(error) => Response {
                store: None,
                outcome: Outcome::Failed(error, None),
            },
        }
    }
}

async fn perform(store: &Store, action: Action) -> Outcome {
    match action {
        Action::Restore => {
            let config = match store.load().await {
                Ok(Some(config)) => config,
                Ok(None) => return Outcome::Setup,
                Err(error) => return Outcome::Failed(error, None),
            };
            match Reader::connect(&config).await {
                Ok((reader, folders)) => Outcome::Connected(reader, folders),
                Err(error) => Outcome::Failed(error, Some(config.session_url)),
            }
        }
        Action::Connect(config) => {
            let (reader, folders) = match Reader::connect(&config).await {
                Ok(connected) => connected,
                Err(error) => return Outcome::Failed(error, None),
            };
            match store.save(&config).await {
                Ok(()) => Outcome::Connected(reader, folders),
                Err(error) => Outcome::Failed(error, None),
            }
        }
        Action::Forget => match store.clear().await {
            Ok(()) => Outcome::Setup,
            Err(error) => Outcome::Failed(error, None),
        },
    }
}

#[derive(Clone)]
pub struct App {
    pub screen: StoredSignal<Screen>,
    pub mail: Mail,
    pub busy: StoredSignal<bool>,
    pub error: StoredSignal<Option<Error>>,
    pub saved_url: StoredSignal<String>,
    pub retry_saved: StoredSignal<bool>,
    store: StoredSignal<Option<Store>>,
    directory: StoredSignal<Option<Result<PathBuf, Error>>>,
    request: StoredSignal<Option<Request>>,
    sequence: Rc<Cell<u64>>,
}

impl App {
    pub fn new(ctx: &SetupContext) -> Self {
        let app = Self {
            screen: ctx.create_signal(Screen::Starting),
            mail: Mail::new(ctx),
            busy: ctx.create_signal(false),
            error: ctx.create_signal(None),
            saved_url: ctx.create_signal(String::new()),
            retry_saved: ctx.create_signal(false),
            store: ctx.create_signal(None),
            directory: ctx.create_signal(None),
            request: ctx.create_signal(None),
            sequence: Rc::new(Cell::new(0)),
        };
        let result =
            ctx.create_resource(app.request.clone(), |request: Option<Request>| async move {
                let request = request?;
                let sequence = request.sequence;
                let fallback_store = request.store.clone();
                let response = reactive::run_in_background(request.execute())
                    .await
                    .unwrap_or(Response {
                        store: fallback_store,
                        outcome: Outcome::Failed(Error::Storage, None),
                    });
                Some((sequence, response))
            });
        {
            let app = app.clone();
            ctx.create_effect(move |_, _| {
                if let ResourceState::Ready(Some((sequence, response))) = result.read()
                    && let Some(request) = app
                        .request
                        .read()
                        .filter(|request| request.sequence == sequence)
                {
                    app.request.update(None);
                    app.store.update(response.store);
                    app.busy.update_if_changes(false);
                    app.apply(request.action, response.outcome);
                }
            });
        }
        app
    }

    pub fn start(&self, ctx: &SetupContext) {
        if self.directory.read().is_none() {
            self.directory.update(Some(config::directory(ctx)));
            self.restore();
        }
    }

    pub fn restore(&self) {
        if !self.busy.read() && self.screen.read() != Screen::Mail {
            self.screen.update_if_changes(Screen::Starting);
            self.begin(Action::Restore);
        }
    }

    pub fn connect(&self, url: &str, token: &str) {
        if self.busy.read() || self.screen.read() != Screen::Setup {
            return;
        }
        match ConnectionConfig::validate(url, token) {
            Ok(config) => self.begin(Action::Connect(config)),
            Err(error) => self.error.update(Some(error)),
        }
    }

    pub fn sample(&self) {
        if self.busy.read() || self.screen.read() != Screen::Setup {
            return;
        }
        self.error.update_if_changes(None);
        self.mail.open_sample();
        self.screen.update_if_changes(Screen::Mail);
    }

    pub fn forget(&self) {
        if self.busy.read() || self.screen.read() != Screen::Mail {
            return;
        }
        if self.mail.is_sample.read() {
            self.mail.reset();
            self.screen.update_if_changes(Screen::Setup);
        } else {
            self.mail.suspend(true);
            self.begin(Action::Forget);
        }
    }

    fn begin(&self, action: Action) {
        let sequence = self.sequence.get() + 1;
        self.sequence.set(sequence);
        self.error.update_if_changes(None);
        self.busy.update_if_changes(true);
        self.request.update(Some(Request {
            sequence,
            action,
            directory: self.directory.read().unwrap_or(Err(Error::Storage)),
            store: self.store.read(),
        }));
    }

    fn apply(&self, action: Action, outcome: Outcome) {
        match outcome {
            Outcome::Setup => {
                self.mail.reset();
                self.saved_url.update_if_changes(String::new());
                self.retry_saved.update_if_changes(false);
                self.screen.update_if_changes(Screen::Setup);
            }
            Outcome::Connected(reader, folders) => {
                self.saved_url.update_if_changes(String::new());
                self.retry_saved.update_if_changes(false);
                self.mail.open_online(reader, folders);
                self.screen.update_if_changes(Screen::Mail);
            }
            Outcome::Failed(error, saved_url) => {
                if matches!(action, Action::Restore) {
                    let can_retry = !matches!(
                        error,
                        Error::Authentication | Error::InvalidUrl | Error::InvalidToken
                    );
                    self.retry_saved.update_if_changes(can_retry);
                    self.saved_url
                        .update_if_changes(saved_url.unwrap_or_default());
                }
                self.error.update_if_changes(Some(error));
                if matches!(action, Action::Forget) {
                    self.mail.suspend(false);
                } else {
                    self.screen.update_if_changes(Screen::Setup);
                }
            }
        }
    }
}
