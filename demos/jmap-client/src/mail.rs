use std::{collections::HashSet, rc::Rc};

use reactive::prelude::*;

use crate::{
    fixtures::{self, SampleFolder, SampleId},
    jmap::{Cursor, Detail, Error, MessageBody, Page, Reader},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub inbox: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MessageId {
    Sample(SampleId),
    Online(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: MessageId,
    pub sender: String,
    pub subject: String,
    pub date: String,
    pub preview: String,
}

#[derive(Clone)]
enum Source {
    Sample,
    Online(Reader),
}

#[derive(Clone)]
struct Request {
    id: u64,
    reader: Reader,
    folder: String,
    cursor: Option<Cursor>,
    anchor: Option<MessageId>,
}

#[derive(Clone)]
struct DetailRequest {
    sequence: u64,
    reader: Reader,
    message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    Idle,
    Loading,
    Ready(Rc<Detail>),
    Removed,
    Failed(Error),
}

#[derive(Clone)]
pub struct Mail {
    pub folders: StoredSignal<Rc<[Folder]>>,
    pub folder: StoredSignal<Option<Folder>>,
    pub rows: StoredSignal<Rc<[Summary]>>,
    selected: StoredSignal<Option<MessageId>>,
    reading: StoredSignal<Reading>,
    detail_request: StoredSignal<Option<DetailRequest>>,
    pub scroll: ListState,
    pub has_more: StoredSignal<bool>,
    pub loading: StoredSignal<bool>,
    pub error: StoredSignal<Option<Error>>,
    pub is_sample: StoredSignal<bool>,
    source: StoredSignal<Option<Source>>,
    cursor: StoredSignal<Option<Cursor>>,
    queried: StoredSignal<Rc<HashSet<String>>>,
    request: StoredSignal<Option<Request>>,
    sequence: Rc<std::cell::Cell<u64>>,
    suspended: StoredSignal<bool>,
}

impl Mail {
    pub fn new(ctx: &SetupContext) -> Self {
        let mail = Self {
            folders: ctx.create_signal(Rc::from([])),
            folder: ctx.create_signal(None),
            rows: ctx.create_signal(Rc::from([])),
            selected: ctx.create_signal(None),
            reading: ctx.create_signal(Reading::Idle),
            detail_request: ctx.create_signal(None),
            scroll: ListState::new(ctx),
            has_more: ctx.create_signal(false),
            loading: ctx.create_signal(false),
            error: ctx.create_signal(None),
            is_sample: ctx.create_signal(false),
            source: ctx.create_signal(None),
            cursor: ctx.create_signal(None),
            queried: ctx.create_signal(Rc::default()),
            request: ctx.create_signal(None),
            sequence: Rc::new(std::cell::Cell::new(0)),
            suspended: ctx.create_signal(false),
        };
        let resource = ctx.create_resource(
            mail.request.clone(),
            |request: Option<Request>| async move {
                let request = request?;
                let id = request.id;
                let work = reactive::run_in_background(async move {
                    request
                        .reader
                        .page(&request.folder, request.cursor.as_ref())
                        .await
                })
                .await;
                Some((id, work.unwrap_or(Err(Error::Network))))
            },
        );
        {
            let mail = mail.clone();
            ctx.create_effect(move |_, _| {
                if let ResourceState::Ready(Some((id, result))) = resource.read() {
                    mail.finish_page(id, result);
                }
            });
        }
        {
            let mail = mail.clone();
            ctx.create_effect(move |_, _| {
                let visible = mail.scroll.visible_range().read();
                let count = mail.rows.read().len();
                if !mail.is_sample.read()
                    && !mail.loading.read()
                    && mail.error.read().is_none()
                    && mail.has_more.read()
                    && !visible.is_empty()
                    && visible.end.saturating_add(5) >= count
                {
                    mail.load_more();
                }
            });
        }
        let resource = ctx.create_resource(
            mail.detail_request.clone(),
            |request: Option<DetailRequest>| async move {
                let request = request?;
                let sequence = request.sequence;
                let result = reactive::run_in_background(async move {
                    request.reader.detail(&request.message).await
                })
                .await
                .unwrap_or(Err(Error::Network))
                .map(|detail| detail.map(Rc::new));
                Some((sequence, result))
            },
        );
        {
            let mail = mail.clone();
            ctx.create_effect(move |_, _| {
                if let ResourceState::Ready(Some((sequence, result))) = resource.read() {
                    mail.finish_detail(sequence, result);
                }
            });
        }
        mail
    }

    pub fn selected(&self) -> ReadStoredSignal<Option<MessageId>> {
        self.selected.clone().read_only()
    }

    pub fn reading(&self) -> ReadStoredSignal<Reading> {
        self.reading.clone().read_only()
    }

    pub fn select(&self, message: MessageId) -> bool {
        if self.suspended.read() {
            return false;
        }
        if self.selected.read().as_ref() != Some(&message) {
            self.selected.update(Some(message));
            self.load_detail();
        }
        true
    }

    pub fn clear_selection(&self) {
        self.detail_request.update(None);
        self.selected.update_if_changes(None);
        self.reading.update_if_changes(Reading::Idle);
    }

    pub fn retry_detail(&self) {
        if !self.suspended.read() && matches!(self.reading.read(), Reading::Failed(_)) {
            self.load_detail();
        }
    }

    fn load_detail(&self) {
        match (self.source.read(), self.selected.read()) {
            (Some(Source::Online(reader)), Some(MessageId::Online(message))) => {
                self.reading.update_if_changes(Reading::Loading);
                self.detail_request.update(Some(DetailRequest {
                    sequence: self.next_sequence(),
                    reader,
                    message,
                }));
            }
            (Some(Source::Sample), Some(MessageId::Sample(id))) => {
                let body = match fixtures::body(id) {
                    fixtures::Body::Text(text) => Some(MessageBody {
                        text: text.into(),
                        truncated: false,
                        incomplete: false,
                    }),
                    fixtures::Body::Unavailable => None,
                    fixtures::Body::Removed => {
                        self.reading.update(Reading::Removed);
                        return;
                    }
                };
                if let Some(row) = self
                    .rows
                    .read()
                    .iter()
                    .find(|row| row.id == MessageId::Sample(id))
                {
                    self.reading.update(Reading::Ready(Rc::new(Detail {
                        subject: row.subject.clone(),
                        sender: row.sender.clone(),
                        recipients: "To Sample Reader".into(),
                        date: row.date.clone(),
                        body,
                    })));
                }
            }
            _ => self.reading.update_if_changes(Reading::Idle),
        }
    }

    fn finish_detail(&self, sequence: u64, result: Result<Option<Rc<Detail>>, Error>) {
        if self
            .detail_request
            .read()
            .is_some_and(|request| request.sequence == sequence)
        {
            self.detail_request.update(None);
            self.reading.update(match result {
                Ok(Some(detail)) => Reading::Ready(detail),
                Ok(None) => Reading::Removed,
                Err(error) => Reading::Failed(error),
            });
        }
    }

    pub fn open_sample(&self) {
        let folders = SampleFolder::ALL
            .into_iter()
            .map(|folder| Folder {
                id: folder.id().into(),
                name: folder.name().into(),
                inbox: folder == SampleFolder::Inbox,
            })
            .collect();
        self.open(Source::Sample, folders);
    }

    pub fn open_online(&self, reader: Reader, folders: Vec<Folder>) {
        self.open(Source::Online(reader), folders);
    }

    fn open(&self, source: Source, folders: Vec<Folder>) {
        self.reset();
        let initial = folders
            .iter()
            .find(|folder| folder.inbox)
            .or_else(|| folders.first())
            .cloned();
        self.is_sample.update(matches!(source, Source::Sample));
        self.source.update(Some(source));
        self.folders.update(folders);
        if let Some(folder) = initial {
            self.choose_folder(folder);
        }
    }

    pub fn choose_folder(&self, folder: Folder) {
        if self.suspended.read() || self.folder.read().as_ref() == Some(&folder) {
            return;
        }
        self.reset_page();
        self.folder.update(Some(folder));
        self.clear_selection();
        self.scroll.scroll_to(0, ScrollAlign::Start, false);
        self.refresh();
    }

    pub fn refresh(&self) {
        if self.suspended.read() {
            return;
        }
        let rows = self.rows.read();
        let visible = self.scroll.visible_range().read();
        let anchor = rows
            .get(visible.start)
            .filter(|_| !visible.is_empty())
            .map(|row| row.id.clone());
        match self.source.read() {
            Some(Source::Sample) => {
                let Some(folder) = self.sample_folder() else {
                    return;
                };
                let (first, mut more) = fixtures::page(folder, 0);
                let mut replacement = first.to_vec();
                while more && replacement.len() < rows.len() {
                    let (page, has_more) = fixtures::page(folder, replacement.len());
                    replacement.extend_from_slice(&page);
                    more = has_more;
                }
                self.replace(replacement.into(), anchor);
                self.has_more.update_if_changes(more);
            }
            Some(Source::Online(reader)) => {
                if self.reading.read() == Reading::Loading {
                    self.load_detail();
                }
                self.fetch(reader, None, anchor);
            }
            None => {}
        }
    }

    pub fn load_more(&self) {
        if self.suspended.read() || self.loading.read() || !self.has_more.read() {
            return;
        }
        match self.source.read() {
            Some(Source::Sample) => {
                let Some(folder) = self.sample_folder() else {
                    return;
                };
                let rows = self.rows.read();
                let (page, more) = fixtures::page(folder, rows.len());
                self.rows
                    .update(rows.iter().chain(page.iter()).cloned().collect::<Rc<[_]>>());
                self.has_more.update_if_changes(more);
            }
            Some(Source::Online(reader)) => {
                if let Some(cursor) = self.cursor.read() {
                    self.fetch(reader, Some(cursor), None);
                }
            }
            None => {}
        }
    }

    fn sample_folder(&self) -> Option<SampleFolder> {
        let folder = self.folder.read()?;
        SampleFolder::ALL
            .into_iter()
            .find(|sample| sample.id() == folder.id)
    }

    fn next_sequence(&self) -> u64 {
        let id = self.sequence.get() + 1;
        self.sequence.set(id);
        id
    }

    fn fetch(&self, reader: Reader, cursor: Option<Cursor>, anchor: Option<MessageId>) {
        let Some(folder) = self.folder.read() else {
            return;
        };
        let id = self.next_sequence();
        self.loading.update_if_changes(true);
        self.error.update_if_changes(None);
        self.request.update(Some(Request {
            id,
            reader,
            folder: folder.id,
            cursor,
            anchor,
        }));
    }

    fn finish_page(&self, id: u64, result: Result<Page, Error>) {
        if let Some(request) = self.request.read().filter(|request| request.id == id) {
            self.request.update(None);
            self.loading.update_if_changes(false);
            self.apply_page(request, result);
        }
    }

    fn apply_page(&self, request: Request, result: Result<Page, Error>) {
        let append = request.cursor.is_some();
        let mut seen = if append {
            self.queried.read()
        } else {
            Rc::default()
        };
        let page = match result {
            Ok(page) if !page.queried_ids.iter().any(|id| seen.contains(id)) => page,
            Ok(_) | Err(Error::StalePage) => {
                self.cursor.update(None);
                self.has_more.update_if_changes(false);
                self.error.update(Some(Error::StalePage));
                return;
            }
            Err(error) => {
                if !append {
                    self.cursor.update(None);
                    self.has_more.update_if_changes(false);
                }
                self.error.update(Some(error));
                return;
            }
        };
        Rc::make_mut(&mut seen).extend(page.queried_ids);
        self.queried.update(seen);
        if append {
            let rows = self.rows.read();
            self.rows
                .update(rows.iter().cloned().chain(page.rows).collect::<Rc<[_]>>());
        } else {
            self.replace(page.rows.into(), request.anchor);
        }
        self.has_more.update_if_changes(page.next.is_some());
        self.cursor.update(page.next);
    }

    fn replace(&self, rows: Rc<[Summary]>, anchor: Option<MessageId>) {
        let index = anchor.and_then(|id| rows.iter().position(|row| row.id == id));
        let visible = self.scroll.visible_range().read();
        self.rows.update(rows);
        if let Some(index) = index.filter(|&index| index != visible.start) {
            self.scroll.scroll_to(index, ScrollAlign::Start, false);
        }
    }

    fn reset_page(&self) {
        self.request.update(None);
        self.loading.update_if_changes(false);
        self.error.update_if_changes(None);
        self.rows.update(Rc::from([]));
        self.has_more.update_if_changes(false);
        self.cursor.update(None);
        self.queried.update(Rc::default());
    }

    pub fn suspend(&self, suspended: bool) {
        self.suspended.update_if_changes(suspended);
        if suspended {
            self.request.update(None);
            self.detail_request.update(None);
            self.loading.update_if_changes(false);
        } else if self.reading.read() == Reading::Loading && self.detail_request.read().is_none() {
            self.load_detail();
        }
    }

    pub fn reset(&self) {
        self.clear_selection();
        self.suspended.update_if_changes(false);
        self.source.update(None);
        self.folders.update(Rc::from([]));
        self.folder.update(None);
        self.reset_page();
        self.scroll.scroll_to(0, ScrollAlign::Start, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reactive::core::ReactiveScope;

    #[test]
    fn sample_refresh_keeps_loaded_pages_and_selection_until_folder_changes() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        mail.open_sample();
        mail.load_more();
        let rows = mail.rows.read();
        let selected = rows[16].id.clone();
        assert!(mail.select(selected.clone()));
        mail.refresh();
        assert_eq!(mail.rows.read(), rows);
        assert_eq!(mail.selected.read(), Some(selected));
        mail.choose_folder(mail.folders.read()[2].clone());
        assert!(mail.rows.read().is_empty());
        assert!(!mail.has_more.read());
        assert_eq!(mail.selected.read(), None);
        mail.reset();
        assert!(mail.folder.read().is_none());
    }

    #[test]
    fn detail_requests_are_scoped_to_selection_refresh_and_connection() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        let inbox = Folder {
            id: "inbox".into(),
            name: "Inbox".into(),
            inbox: true,
        };
        let archive = Folder {
            id: "archive".into(),
            name: "Archive".into(),
            inbox: false,
        };
        mail.open_online(Reader::fixture(), vec![inbox, archive.clone()]);

        mail.select(MessageId::Online("first".into()));
        let first = mail.detail_request.read().unwrap().sequence;
        mail.select(MessageId::Online("second".into()));
        let second = mail.detail_request.read().unwrap().sequence;
        mail.finish_detail(first, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Loading);

        mail.refresh();
        let refreshed = mail.detail_request.read().unwrap().sequence;
        mail.finish_detail(second, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Loading);
        mail.finish_detail(refreshed, Err(Error::Network));
        assert_eq!(mail.reading.read(), Reading::Failed(Error::Network));

        mail.retry_detail();
        let retry = mail.detail_request.read().unwrap().sequence;
        mail.suspend(true);
        mail.finish_detail(retry, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Loading);
        mail.suspend(false);
        let resumed = mail.detail_request.read().unwrap().sequence;
        assert_ne!(retry, resumed);
        mail.choose_folder(archive);
        mail.finish_detail(resumed, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Idle);

        mail.select(MessageId::Online("third".into()));
        let disconnected = mail.detail_request.read().unwrap().sequence;
        mail.reset();
        mail.finish_detail(disconnected, Ok(None));
        assert_eq!(mail.reading.read(), Reading::Idle);
    }

    #[test]
    fn online_pages_cannot_complete_into_a_new_folder_refresh_or_disconnected_view() {
        let scope = ReactiveScope::new();
        let mail = Mail::new(&SetupContext::new_root(&scope));
        let folder = |id: &str, inbox| Folder {
            id: id.into(),
            name: id.into(),
            inbox,
        };
        let inbox = folder("inbox", true);
        let archive = folder("archive", false);
        mail.open_online(Reader::fixture(), vec![archive.clone(), inbox]);
        let initial = mail.request.read().unwrap();

        mail.choose_folder(archive);
        let changed = mail.request.read().unwrap();
        mail.finish_page(initial.id, Err(Error::Network));
        assert_eq!(mail.request.read().unwrap().id, changed.id);
        assert!(mail.loading.read());
        assert_eq!(mail.error.read(), None);

        mail.refresh();
        let refreshed = mail.request.read().unwrap();
        mail.finish_page(changed.id, Err(Error::StalePage));
        assert_eq!(mail.request.read().unwrap().id, refreshed.id);
        mail.finish_page(refreshed.id, Err(Error::Network));
        assert!(!mail.loading.read());
        assert_eq!(mail.error.read(), Some(Error::Network));

        mail.refresh();
        let disconnected = mail.request.read().unwrap();
        mail.reset();
        mail.finish_page(disconnected.id, Err(Error::Network));
        assert!(mail.rows.read().is_empty());
        assert_eq!(mail.error.read(), None);
    }
}
