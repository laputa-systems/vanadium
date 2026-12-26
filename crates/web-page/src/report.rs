//! A host function captures only a traced queue. The borrowed host is used
//! between scripts and never stored in a callback or exposed to the realm.

use super::{Error, Host, scripts};
use js_engine::{Args, Context, Gc, JsResult, JsString, Lease, List, Value, cell};

const MAX_EVENTS: usize = 1 << 17;
const MAX_UNITS: usize = 4 << 20;
const MAX_LABEL: usize = 4096;
const INVALID: Error = Error::Failed("invalid host script message");

cell! { struct Event { label: Value, number: u32, text: Value } }
cell! { struct Queue {
    events: List<Gc<Event>>, remaining: usize, units: usize, invalid: bool, limited: bool
} }

pub(super) struct Report {
    queue: Gc<Queue>,
    pin: Lease<Queue>,
}

fn length(value: Value) -> Option<usize> {
    Some(value.downcast::<JsString>()?.borrow()?.length.get())
}

fn publish(cx: &Context, args: Args<'_>) -> JsResult<Value> {
    cx.poll()?;
    let queue = args.captured(0).downcast::<Queue>().and_then(Gc::borrow)
        .ok_or_else(|| cx.type_error("missing host queue"))?;
    let label = args.get(0);
    let text = args.get(2);
    // Keep failures sticky even if a callback catches the exception.
    let invalid = || {
        queue.invalid.set(true);
        cx.type_error("expected publish(string, uint32, string)")
    };
    let (Some(name), Some(number), Some(data)) = (length(label), args.get(1).as_number(), length(text))
        else { return Err(invalid()); };
    if args.count() != 3 || number != f64::from(number as u32) { return Err(invalid()); }
    let remaining = queue.remaining.get();
    let units = queue.units.get();
    if remaining == 0 || name > MAX_LABEL || name + data > units {
        queue.limited.set(true);
        return Err(cx.range_error("host script message limit"));
    }
    queue.remaining.set(remaining - 1);
    queue.units.set(units - name - data);
    let event = cx.heap().try_alloc(Event::new(label, number as u32, text))?;
    queue.events.get().push(cx.heap(), event)?;
    Ok(Value::undefined())
}

impl Report {
    pub(super) fn new(cx: &Context) -> Result<Self, Error> {
        scripts::poll(cx)?;
        let queue = Queue::new(cx.heap().list_of(), MAX_EVENTS, MAX_UNITS, false, false);
        let queue = cx.heap().try_alloc(queue).map_err(|_| scripts::failure(cx, "host queue"))?;
        Ok(Self { queue, pin: queue.borrow().ok_or(Error::Limit)? })
    }

    pub(super) fn binding(&self, cx: &Context) -> JsResult<Value> {
        cx.native_function(publish, &[self.queue.into()])
    }

    pub(super) fn check(&self) -> Result<(), Error> {
        if self.pin.limited.get() { return Err(Error::Limit); }
        if self.pin.invalid.get() { return Err(INVALID); }
        Ok(())
    }

    pub(super) fn deliver(&self, cx: &Context, host: &mut impl Host) -> Result<(), Error> {
        scripts::poll(cx)?;
        self.check()?;
        let events = self.pin.events.get();
        for i in 0..events.len() {
            scripts::poll(cx)?;
            let event = events.get(i).and_then(Gc::borrow).ok_or(Error::Limit)?;
            let label = cx.with_str(event.label.get(), String::from_utf16)
                .map_err(|_| scripts::failure(cx, "host message label"))?.map_err(|_| INVALID)?;
            let result = cx.with_str(event.text.get(), |text| host.publish(&label, event.number.get(), text))
                .map_err(|_| scripts::failure(cx, "host message text"))?;
            scripts::poll(cx)?;
            result?;
        }
        events.truncate(0);
        Ok(())
    }
}

#[test]
fn count_and_units_are_cumulative_even_when_a_script_catches_the_error() {
    let cx = Context::new(8 << 20, false).unwrap();
    let label = cx.string("ab").unwrap();
    let text = cx.string("😀").unwrap();
    for (count, units) in [(1, 8), (2, 4)] {
        let report = Report::new(&cx).unwrap();
        let binding = report.binding(&cx).unwrap();
        report.pin.remaining.set(count);
        report.pin.units.set(units);
        let send = || cx.call(binding, Value::undefined(), &[label, Value::number(0.), text]);
        send().unwrap();
        assert_eq!(report.check(), Ok(()));
        assert_eq!(report.pin.events.get().len(), 1);
        report.pin.events.get().truncate(0);
        assert!(send().unwrap_err().exception().is_ok());
        assert_eq!(report.check(), Err(Error::Limit));
        assert!(report.pin.events.get().is_empty());
    }
}
