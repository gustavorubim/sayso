//! Speaking and writing at the same time: while one dictation is recorded, the ones before it
//! are transcribed and written on a thread of their own, always in the order they were spoken.

use super::*;

/// How many dictations may wait. Each can hold up to 15 minutes of audio in memory.
const MAX_WAITING: usize = 5;

#[derive(Default)]
pub(super) struct Flow {
    pub recording: Option<Session>,
    waiting: VecDeque<Job>,
    /// What the writer thread is working on.
    writing: Option<(u64, Arc<AtomicBool>)>,
    pub rewriting: bool,
    /// Tells the writer thread in charge from one that was left behind by `cancel`.
    writer: u64,
    /// What went wrong since the person last saw a result.
    pub notes: Vec<String>,
    pub wrote: bool,
}

enum Job {
    Write(Session),
    /// Write the last dictation once more.
    Again(u64, Arc<AtomicBool>),
}

impl Job {
    fn id(&self) -> u64 {
        match self {
            Job::Write(session) => session.id,
            Job::Again(id, _) => *id,
        }
    }

    fn cancelled(&self) -> &Arc<AtomicBool> {
        match self {
            Job::Write(session) => &session.cancelled,
            Job::Again(_, cancelled) => cancelled,
        }
    }
}

impl Flow {
    /// Dictations that are finished but not written yet.
    fn behind(&self) -> usize {
        self.waiting.len() + usize::from(self.writing.is_some())
    }

    /// Whether the speech model has something to write.
    pub fn is_writing(&self) -> bool {
        self.writing.is_some()
    }

    pub fn is_full(&self) -> bool {
        self.behind() >= MAX_WAITING
    }

    pub fn status(&self) -> Status {
        let phase = match (&self.recording, self.behind()) {
            (Some(_), _) => "recording",
            (None, 0) => "idle",
            (None, _) if self.rewriting => "rewriting",
            (None, _) => "transcribing",
        };
        let capture = self.recording.as_ref().is_some_and(|s| s.kind == Kind::Capture);
        Status {
            phase,
            message: capture.then(|| "computer audio".to_string()),
            waiting: self.behind(),
        }
    }

    /// Tells the interface where things stand. Called with the lock held, so that announcements
    /// arrive in the right order.
    pub fn announce(&mut self) {
        let status = self.news();
        rpc::emit("status", status);
    }

    /// Where things stand, and how it went once everything is done. Results wait until nobody is
    /// speaking.
    pub fn news(&mut self) -> Status {
        let mut status = self.status();
        if status.phase == "idle" {
            let notes = std::mem::take(&mut self.notes);
            let wrote = std::mem::take(&mut self.wrote);
            if !notes.is_empty() {
                status.phase = "error";
                status.message = Some(notes.join(" "));
            } else if wrote {
                status.phase = "done";
            }
        }
        status
    }
}

impl App {
    /// A recording ended by itself: it got too long, or the microphone was unplugged.
    pub(super) fn recording_ended(self: &Arc<Self>, id: u64) {
        self.stop_recording_if(|session| session.id == id);
    }

    /// Stops the recording. With `only`, does nothing unless that shortcut slot started it.
    pub(super) fn stop_recording(self: &Arc<Self>, only: Option<usize>) {
        self.stop_recording_if(|session| only.is_none() || session.slot == only);
    }

    fn stop_recording_if(self: &Arc<Self>, wanted: impl Fn(&Session) -> bool) {
        let mut flow = self.flow.lock().unwrap();
        if !flow.recording.as_ref().is_some_and(wanted) {
            return;
        }
        if let Some(session) = flow.recording.take() {
            // Now, not when its turn to be written comes.
            session.recorder.stop();
            self.enqueue(&mut flow, Job::Write(session));
        }
    }

    /// Writes the last dictation once more, for when the cursor was in the wrong place.
    pub fn again(self: &Arc<Self>) {
        let mut flow = self.flow.lock().unwrap();
        if flow.is_full() {
            // While somebody speaks, the indicator has to keep saying that it listens.
            if flow.recording.is_none() {
                still_writing();
            }
            return;
        }
        let id = self.next_session.fetch_add(1, Ordering::SeqCst);
        self.enqueue(&mut flow, Job::Again(id, Arc::default()));
    }

    fn enqueue(self: &Arc<Self>, flow: &mut Flow, job: Job) {
        flow.waiting.push_back(job);
        if flow.writing.is_none() {
            if let Some(job) = self.next_job(flow) {
                let (app, writer) = (self.clone(), flow.writer);
                std::thread::spawn(move || app.write_jobs(writer, job));
            }
        }
        flow.announce();
        self.flow_changed.notify_all();
    }

    /// Takes the next job off the queue and puts it in charge.
    fn next_job(&self, flow: &mut Flow) -> Option<Job> {
        let job = flow.waiting.pop_front();
        flow.rewriting = false;
        flow.writing = job.as_ref().map(|job| (job.id(), job.cancelled().clone()));
        self.flow_changed.notify_all();
        job
    }

    fn write_jobs(self: &Arc<Self>, writer: u64, first: Job) {
        let mut next = Some(first);
        while let Some(job) = next {
            let outcome = match job {
                Job::Write(session) => self.finish_session(session),
                Job::Again(_, cancelled) => self.write_again(&cancelled),
            };
            let mut flow = self.flow.lock().unwrap();
            if flow.writer != writer {
                return; // cancelled in the meantime, and somebody else has taken over
            }
            match outcome {
                Ok(wrote) => flow.wrote |= wrote,
                Err(e) if flow.notes.contains(&e) => {}
                Err(e) => flow.notes.push(e),
            }
            next = self.next_job(&mut flow);
            flow.announce();
        }
    }

    /// Throws away what is being recorded. If nothing is, throws away what is still to be written.
    pub fn cancel(self: &Arc<Self>) {
        let mut flow = self.flow.lock().unwrap();
        let mut dropped: Vec<Job> = flow.recording.take().map(Job::Write).into_iter().collect();
        if dropped.is_empty() {
            let Some((_, cancelled)) = flow.writing.take() else {
                return; // nothing to cancel
            };
            cancelled.store(true, Ordering::SeqCst);
            // The writer may be waiting for a slow answer. The next dictation should not have to.
            flow.writer += 1;
            flow.rewriting = false;
            dropped.extend(flow.waiting.drain(..));
        }
        for job in &dropped {
            job.cancelled().store(true, Ordering::SeqCst);
            if let Job::Write(session) = job {
                session.recorder.stop();
            }
        }
        self.flow_changed.notify_all();
        if flow.behind() > 0 {
            flow.announce();
        } else {
            flow.wrote = false;
            flow.notes.clear();
            emit_status("done", Some("Cancelled".into()));
        }
        drop(flow);

        let app = self.clone();
        std::thread::spawn(move || {
            for job in dropped {
                let Job::Write(session) = job else { continue };
                let _ = session.recorder.finish();
                // What was already written while speaking is at the cursor, so it belongs in the
                // history as well.
                if let Some(Ok(outcome)) = session.live.map(|worker| worker.join()) {
                    let duration_ms = outcome.samples as u64 * 1000 / SAMPLE_RATE as u64;
                    app.remember(&outcome.text, duration_ms, false, outcome.cost);
                }
            }
        });
    }

    /// Waits until everything spoken before session `id` is written. `false` if it is cancelled.
    pub(super) fn wait_for_turn(&self, id: u64, cancelled: &AtomicBool) -> bool {
        let mut flow = self.flow.lock().unwrap();
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return false;
            }
            let turn = match &flow.writing {
                Some((writing, _)) => *writing == id,
                None => flow.waiting.is_empty(),
            };
            if turn {
                return true;
            }
            flow = self.flow_changed.wait(flow).unwrap();
        }
    }

    /// Waits while Ctrl, Shift, Alt or Win is held to record the next dictation, because they
    /// would turn what is written into other shortcuts. `false` if the writing is cancelled.
    fn wait_for_free_keys(&self, cancelled: &AtomicBool) -> bool {
        let mut flow = self.flow.lock().unwrap();
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return false;
            }
            if !flow.recording.as_ref().is_some_and(|session| session.holds_modifiers) {
                return true;
            }
            flow = self.flow_changed.wait(flow).unwrap();
        }
    }

    /// Writes text at the cursor, one piece at a time.
    pub(super) fn write_out(&self, text: &str, output: &str, cancelled: &AtomicBool) -> Result<(), NotWritten> {
        let restore = self.settings.lock().unwrap().restore_clipboard;
        let _one_at_a_time = self.delivering.lock().unwrap();
        if cancelled.load(Ordering::SeqCst) {
            return Err(NotWritten::default());
        }
        (self.deliver)(text, output, restore, &|| self.wait_for_free_keys(cancelled))
    }

    pub(super) fn set_rewriting(&self, cancelled: &AtomicBool) {
        let mut flow = self.flow.lock().unwrap();
        if !cancelled.load(Ordering::SeqCst) {
            flow.rewriting = true;
            flow.announce();
        }
    }

    pub(super) fn write_again(&self, cancelled: &AtomicBool) -> Result<bool, String> {
        let last = self.last.lock().unwrap().clone().or_else(|| {
            // Since the start of the app nothing was said yet, but the history may know.
            let settings = self.settings.lock().unwrap();
            let history = self.history.lock().unwrap();
            history.first().map(|item| Last {
                text: item.text.clone() + if settings.trailing_space { " " } else { "" },
                output: settings.output.clone(),
            })
        });
        let last = last.ok_or("There is nothing to write again yet.")?;
        let written = self.write_out(&last.text, &last.output, cancelled);
        let mut kept = self.unwritten.lock().unwrap();
        // Also when only the end of it was kept, because the start had been written.
        let known = !kept.text.trim().is_empty() && last.text.trim().ends_with(kept.text.trim());
        match written {
            Ok(()) => {
                if known {
                    // It reached the cursor after all.
                    kept.text.clear();
                    drop(kept);
                    rpc::emit("unwritten-changed", ());
                }
                Ok(true)
            }
            Err(_) if cancelled.load(Ordering::SeqCst) => Ok(false),
            Err(e) => {
                drop(kept);
                if !known {
                    self.keep_unwritten(&last.text[e.written..], &[]);
                }
                Err(format!("{} {KEPT}", e.why))
            }
        }
    }
}
