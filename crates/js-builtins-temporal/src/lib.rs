//! Intrinsic tables for temporal.

use js_runtime::{
    Attributes, Constructor, Entry, EntryKey, EntryValue, Intrinsic, Symbol, constant,
    constructor, getter, unsupported_method,
};

pub const NOW: &[Entry] = &[
    unsupported_method("instant", 0, "Temporal.Now.instant"),
    unsupported_method("timeZoneId", 0, "Temporal.Now.timeZoneId"),
    unsupported_method("plainDateTimeISO", 0, "Temporal.Now.plainDateTimeISO"),
    unsupported_method("zonedDateTimeISO", 0, "Temporal.Now.zonedDateTimeISO"),
    unsupported_method("plainDateISO", 0, "Temporal.Now.plainDateISO"),
    unsupported_method("plainTimeISO", 0, "Temporal.Now.plainTimeISO"),
    constant(Symbol::ToStringTag, "Temporal.Now"),
];

pub const TEMPORAL: &[Entry] = &[
    Entry::new(EntryKey::Name("Now"), EntryValue::Intrinsic(Intrinsic::TemporalNow), Attributes::METHOD),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

const INSTANT_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "Instant.from"),
    unsupported_method("fromEpochMilliseconds", 1, "Instant.fromEpochMilliseconds"),
    unsupported_method("fromEpochNanoseconds", 1, "Instant.fromEpochNanoseconds"),
    unsupported_method("compare", 2, "Instant.compare"),
];

const INSTANT_PROTOTYPE: &[Entry] = &[
    getter("epochMilliseconds", |cx, _| Err(cx.unsupported("Instant.prototype.epochMilliseconds"))),
    getter("epochNanoseconds", |cx, _| Err(cx.unsupported("Instant.prototype.epochNanoseconds"))),
    unsupported_method("add", 1, "Instant.prototype.add"),
    unsupported_method("subtract", 1, "Instant.prototype.subtract"),
    unsupported_method("until", 1, "Instant.prototype.until"),
    unsupported_method("since", 1, "Instant.prototype.since"),
    unsupported_method("round", 1, "Instant.prototype.round"),
    unsupported_method("equals", 1, "Instant.prototype.equals"),
    unsupported_method("toLocaleString", 0, "Instant.prototype.toLocaleString"),
    unsupported_method("toString", 0, "Instant.prototype.toString"),
    unsupported_method("toJSON", 0, "Instant.prototype.toJSON"),
    unsupported_method("valueOf", 0, "Instant.prototype.valueOf"),
    unsupported_method("toZonedDateTimeISO", 1, "Instant.prototype.toZonedDateTimeISO"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.Instant"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const INSTANT: Constructor = constructor("Instant", 1, |cx, _| Err(cx.unsupported("Instant")),
    INSTANT_STATICS, INSTANT_PROTOTYPE);

const DURATION_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "Duration.from"),
    unsupported_method("compare", 2, "Duration.compare"),
];

const DURATION_PROTOTYPE: &[Entry] = &[
    getter("years", |cx, _| Err(cx.unsupported("Duration.prototype.years"))),
    getter("months", |cx, _| Err(cx.unsupported("Duration.prototype.months"))),
    getter("weeks", |cx, _| Err(cx.unsupported("Duration.prototype.weeks"))),
    getter("days", |cx, _| Err(cx.unsupported("Duration.prototype.days"))),
    getter("hours", |cx, _| Err(cx.unsupported("Duration.prototype.hours"))),
    getter("minutes", |cx, _| Err(cx.unsupported("Duration.prototype.minutes"))),
    getter("seconds", |cx, _| Err(cx.unsupported("Duration.prototype.seconds"))),
    getter("milliseconds", |cx, _| Err(cx.unsupported("Duration.prototype.milliseconds"))),
    getter("microseconds", |cx, _| Err(cx.unsupported("Duration.prototype.microseconds"))),
    getter("nanoseconds", |cx, _| Err(cx.unsupported("Duration.prototype.nanoseconds"))),
    getter("sign", |cx, _| Err(cx.unsupported("Duration.prototype.sign"))),
    getter("blank", |cx, _| Err(cx.unsupported("Duration.prototype.blank"))),
    unsupported_method("with", 1, "Duration.prototype.with"),
    unsupported_method("negated", 0, "Duration.prototype.negated"),
    unsupported_method("abs", 0, "Duration.prototype.abs"),
    unsupported_method("add", 1, "Duration.prototype.add"),
    unsupported_method("subtract", 1, "Duration.prototype.subtract"),
    unsupported_method("round", 1, "Duration.prototype.round"),
    unsupported_method("total", 1, "Duration.prototype.total"),
    unsupported_method("toLocaleString", 0, "Duration.prototype.toLocaleString"),
    unsupported_method("toString", 0, "Duration.prototype.toString"),
    unsupported_method("toJSON", 0, "Duration.prototype.toJSON"),
    unsupported_method("valueOf", 0, "Duration.prototype.valueOf"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.Duration"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const DURATION: Constructor = constructor("Duration", 0, |cx, _| Err(cx.unsupported("Duration")),
    DURATION_STATICS, DURATION_PROTOTYPE);

const PLAIN_DATE_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "PlainDate.from"),
    unsupported_method("compare", 2, "PlainDate.compare"),
];

const PLAIN_DATE_PROTOTYPE: &[Entry] = &[
    getter("era", |cx, _| Err(cx.unsupported("PlainDate.prototype.era"))),
    getter("eraYear", |cx, _| Err(cx.unsupported("PlainDate.prototype.eraYear"))),
    getter("calendarId", |cx, _| Err(cx.unsupported("PlainDate.prototype.calendarId"))),
    getter("year", |cx, _| Err(cx.unsupported("PlainDate.prototype.year"))),
    getter("month", |cx, _| Err(cx.unsupported("PlainDate.prototype.month"))),
    getter("monthCode", |cx, _| Err(cx.unsupported("PlainDate.prototype.monthCode"))),
    getter("day", |cx, _| Err(cx.unsupported("PlainDate.prototype.day"))),
    getter("dayOfWeek", |cx, _| Err(cx.unsupported("PlainDate.prototype.dayOfWeek"))),
    getter("dayOfYear", |cx, _| Err(cx.unsupported("PlainDate.prototype.dayOfYear"))),
    getter("weekOfYear", |cx, _| Err(cx.unsupported("PlainDate.prototype.weekOfYear"))),
    getter("yearOfWeek", |cx, _| Err(cx.unsupported("PlainDate.prototype.yearOfWeek"))),
    getter("daysInWeek", |cx, _| Err(cx.unsupported("PlainDate.prototype.daysInWeek"))),
    getter("daysInMonth", |cx, _| Err(cx.unsupported("PlainDate.prototype.daysInMonth"))),
    getter("daysInYear", |cx, _| Err(cx.unsupported("PlainDate.prototype.daysInYear"))),
    getter("monthsInYear", |cx, _| Err(cx.unsupported("PlainDate.prototype.monthsInYear"))),
    getter("inLeapYear", |cx, _| Err(cx.unsupported("PlainDate.prototype.inLeapYear"))),
    unsupported_method("toPlainYearMonth", 0, "PlainDate.prototype.toPlainYearMonth"),
    unsupported_method("toPlainMonthDay", 0, "PlainDate.prototype.toPlainMonthDay"),
    unsupported_method("add", 1, "PlainDate.prototype.add"),
    unsupported_method("subtract", 1, "PlainDate.prototype.subtract"),
    unsupported_method("with", 1, "PlainDate.prototype.with"),
    unsupported_method("withCalendar", 1, "PlainDate.prototype.withCalendar"),
    unsupported_method("until", 1, "PlainDate.prototype.until"),
    unsupported_method("since", 1, "PlainDate.prototype.since"),
    unsupported_method("equals", 1, "PlainDate.prototype.equals"),
    unsupported_method("toPlainDateTime", 0, "PlainDate.prototype.toPlainDateTime"),
    unsupported_method("toZonedDateTime", 1, "PlainDate.prototype.toZonedDateTime"),
    unsupported_method("toString", 0, "PlainDate.prototype.toString"),
    unsupported_method("toLocaleString", 0, "PlainDate.prototype.toLocaleString"),
    unsupported_method("toJSON", 0, "PlainDate.prototype.toJSON"),
    unsupported_method("valueOf", 0, "PlainDate.prototype.valueOf"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.PlainDate"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const PLAIN_DATE: Constructor = constructor("PlainDate", 3, |cx, _| Err(cx.unsupported("PlainDate")),
    PLAIN_DATE_STATICS, PLAIN_DATE_PROTOTYPE);

const PLAIN_TIME_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "PlainTime.from"),
    unsupported_method("compare", 2, "PlainTime.compare"),
];

const PLAIN_TIME_PROTOTYPE: &[Entry] = &[
    getter("hour", |cx, _| Err(cx.unsupported("PlainTime.prototype.hour"))),
    getter("minute", |cx, _| Err(cx.unsupported("PlainTime.prototype.minute"))),
    getter("second", |cx, _| Err(cx.unsupported("PlainTime.prototype.second"))),
    getter("millisecond", |cx, _| Err(cx.unsupported("PlainTime.prototype.millisecond"))),
    getter("microsecond", |cx, _| Err(cx.unsupported("PlainTime.prototype.microsecond"))),
    getter("nanosecond", |cx, _| Err(cx.unsupported("PlainTime.prototype.nanosecond"))),
    unsupported_method("add", 1, "PlainTime.prototype.add"),
    unsupported_method("subtract", 1, "PlainTime.prototype.subtract"),
    unsupported_method("with", 1, "PlainTime.prototype.with"),
    unsupported_method("until", 1, "PlainTime.prototype.until"),
    unsupported_method("since", 1, "PlainTime.prototype.since"),
    unsupported_method("round", 1, "PlainTime.prototype.round"),
    unsupported_method("equals", 1, "PlainTime.prototype.equals"),
    unsupported_method("toLocaleString", 0, "PlainTime.prototype.toLocaleString"),
    unsupported_method("toString", 0, "PlainTime.prototype.toString"),
    unsupported_method("toJSON", 0, "PlainTime.prototype.toJSON"),
    unsupported_method("valueOf", 0, "PlainTime.prototype.valueOf"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.PlainTime"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const PLAIN_TIME: Constructor = constructor("PlainTime", 0, |cx, _| Err(cx.unsupported("PlainTime")),
    PLAIN_TIME_STATICS, PLAIN_TIME_PROTOTYPE);

const PLAIN_DATE_TIME_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "PlainDateTime.from"),
    unsupported_method("compare", 2, "PlainDateTime.compare"),
];

const PLAIN_DATE_TIME_PROTOTYPE: &[Entry] = &[
    getter("calendarId", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.calendarId"))),
    getter("era", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.era"))),
    getter("eraYear", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.eraYear"))),
    getter("year", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.year"))),
    getter("month", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.month"))),
    getter("monthCode", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.monthCode"))),
    getter("day", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.day"))),
    getter("hour", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.hour"))),
    getter("minute", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.minute"))),
    getter("second", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.second"))),
    getter("millisecond", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.millisecond"))),
    getter("microsecond", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.microsecond"))),
    getter("nanosecond", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.nanosecond"))),
    getter("dayOfWeek", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.dayOfWeek"))),
    getter("dayOfYear", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.dayOfYear"))),
    getter("weekOfYear", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.weekOfYear"))),
    getter("yearOfWeek", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.yearOfWeek"))),
    getter("daysInWeek", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.daysInWeek"))),
    getter("daysInMonth", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.daysInMonth"))),
    getter("daysInYear", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.daysInYear"))),
    getter("monthsInYear", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.monthsInYear"))),
    getter("inLeapYear", |cx, _| Err(cx.unsupported("PlainDateTime.prototype.inLeapYear"))),
    unsupported_method("with", 1, "PlainDateTime.prototype.with"),
    unsupported_method("withCalendar", 1, "PlainDateTime.prototype.withCalendar"),
    unsupported_method("withPlainTime", 0, "PlainDateTime.prototype.withPlainTime"),
    unsupported_method("add", 1, "PlainDateTime.prototype.add"),
    unsupported_method("subtract", 1, "PlainDateTime.prototype.subtract"),
    unsupported_method("until", 1, "PlainDateTime.prototype.until"),
    unsupported_method("since", 1, "PlainDateTime.prototype.since"),
    unsupported_method("round", 1, "PlainDateTime.prototype.round"),
    unsupported_method("equals", 1, "PlainDateTime.prototype.equals"),
    unsupported_method("toLocaleString", 0, "PlainDateTime.prototype.toLocaleString"),
    unsupported_method("toJSON", 0, "PlainDateTime.prototype.toJSON"),
    unsupported_method("toString", 0, "PlainDateTime.prototype.toString"),
    unsupported_method("valueOf", 0, "PlainDateTime.prototype.valueOf"),
    unsupported_method("toZonedDateTime", 1, "PlainDateTime.prototype.toZonedDateTime"),
    unsupported_method("toPlainDate", 0, "PlainDateTime.prototype.toPlainDate"),
    unsupported_method("toPlainTime", 0, "PlainDateTime.prototype.toPlainTime"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.PlainDateTime"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const PLAIN_DATE_TIME: Constructor = constructor("PlainDateTime", 3, |cx, _| Err(cx.unsupported("PlainDateTime")),
    PLAIN_DATE_TIME_STATICS, PLAIN_DATE_TIME_PROTOTYPE);

const PLAIN_MONTH_DAY_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "PlainMonthDay.from"),
];

const PLAIN_MONTH_DAY_PROTOTYPE: &[Entry] = &[
    getter("calendarId", |cx, _| Err(cx.unsupported("PlainMonthDay.prototype.calendarId"))),
    getter("monthCode", |cx, _| Err(cx.unsupported("PlainMonthDay.prototype.monthCode"))),
    getter("day", |cx, _| Err(cx.unsupported("PlainMonthDay.prototype.day"))),
    unsupported_method("with", 1, "PlainMonthDay.prototype.with"),
    unsupported_method("equals", 1, "PlainMonthDay.prototype.equals"),
    unsupported_method("toLocaleString", 0, "PlainMonthDay.prototype.toLocaleString"),
    unsupported_method("toString", 0, "PlainMonthDay.prototype.toString"),
    unsupported_method("toJSON", 0, "PlainMonthDay.prototype.toJSON"),
    unsupported_method("valueOf", 0, "PlainMonthDay.prototype.valueOf"),
    unsupported_method("toPlainDate", 1, "PlainMonthDay.prototype.toPlainDate"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.PlainMonthDay"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const PLAIN_MONTH_DAY: Constructor = constructor("PlainMonthDay", 2, |cx, _| Err(cx.unsupported("PlainMonthDay")),
    PLAIN_MONTH_DAY_STATICS, PLAIN_MONTH_DAY_PROTOTYPE);

const PLAIN_YEAR_MONTH_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "PlainYearMonth.from"),
    unsupported_method("compare", 2, "PlainYearMonth.compare"),
];

const PLAIN_YEAR_MONTH_PROTOTYPE: &[Entry] = &[
    getter("calendarId", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.calendarId"))),
    getter("era", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.era"))),
    getter("eraYear", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.eraYear"))),
    getter("year", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.year"))),
    getter("month", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.month"))),
    getter("monthCode", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.monthCode"))),
    getter("daysInYear", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.daysInYear"))),
    getter("daysInMonth", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.daysInMonth"))),
    getter("monthsInYear", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.monthsInYear"))),
    getter("inLeapYear", |cx, _| Err(cx.unsupported("PlainYearMonth.prototype.inLeapYear"))),
    unsupported_method("with", 1, "PlainYearMonth.prototype.with"),
    unsupported_method("add", 1, "PlainYearMonth.prototype.add"),
    unsupported_method("subtract", 1, "PlainYearMonth.prototype.subtract"),
    unsupported_method("until", 1, "PlainYearMonth.prototype.until"),
    unsupported_method("since", 1, "PlainYearMonth.prototype.since"),
    unsupported_method("equals", 1, "PlainYearMonth.prototype.equals"),
    unsupported_method("toLocaleString", 0, "PlainYearMonth.prototype.toLocaleString"),
    unsupported_method("toString", 0, "PlainYearMonth.prototype.toString"),
    unsupported_method("toJSON", 0, "PlainYearMonth.prototype.toJSON"),
    unsupported_method("valueOf", 0, "PlainYearMonth.prototype.valueOf"),
    unsupported_method("toPlainDate", 1, "PlainYearMonth.prototype.toPlainDate"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.PlainYearMonth"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const PLAIN_YEAR_MONTH: Constructor = constructor("PlainYearMonth", 2, |cx, _| Err(cx.unsupported("PlainYearMonth")),
    PLAIN_YEAR_MONTH_STATICS, PLAIN_YEAR_MONTH_PROTOTYPE);

const ZONED_DATE_TIME_STATICS: &[Entry] = &[
    unsupported_method("from", 1, "ZonedDateTime.from"),
    unsupported_method("compare", 2, "ZonedDateTime.compare"),
];

const ZONED_DATE_TIME_PROTOTYPE: &[Entry] = &[
    getter("timeZoneId", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.timeZoneId"))),
    getter("calendarId", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.calendarId"))),
    getter("era", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.era"))),
    getter("eraYear", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.eraYear"))),
    getter("year", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.year"))),
    getter("month", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.month"))),
    getter("monthCode", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.monthCode"))),
    getter("day", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.day"))),
    getter("hour", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.hour"))),
    getter("minute", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.minute"))),
    getter("second", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.second"))),
    getter("millisecond", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.millisecond"))),
    getter("microsecond", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.microsecond"))),
    getter("nanosecond", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.nanosecond"))),
    getter("epochMilliseconds", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.epochMilliseconds"))),
    getter("epochNanoseconds", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.epochNanoseconds"))),
    getter("dayOfWeek", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.dayOfWeek"))),
    getter("dayOfYear", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.dayOfYear"))),
    getter("weekOfYear", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.weekOfYear"))),
    getter("yearOfWeek", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.yearOfWeek"))),
    getter("hoursInDay", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.hoursInDay"))),
    getter("daysInWeek", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.daysInWeek"))),
    getter("daysInMonth", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.daysInMonth"))),
    getter("daysInYear", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.daysInYear"))),
    getter("monthsInYear", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.monthsInYear"))),
    getter("inLeapYear", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.inLeapYear"))),
    getter("offsetNanoseconds", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.offsetNanoseconds"))),
    getter("offset", |cx, _| Err(cx.unsupported("ZonedDateTime.prototype.offset"))),
    unsupported_method("with", 1, "ZonedDateTime.prototype.with"),
    unsupported_method("withCalendar", 1, "ZonedDateTime.prototype.withCalendar"),
    unsupported_method("withPlainTime", 0, "ZonedDateTime.prototype.withPlainTime"),
    unsupported_method("withTimeZone", 1, "ZonedDateTime.prototype.withTimeZone"),
    unsupported_method("add", 1, "ZonedDateTime.prototype.add"),
    unsupported_method("subtract", 1, "ZonedDateTime.prototype.subtract"),
    unsupported_method("until", 1, "ZonedDateTime.prototype.until"),
    unsupported_method("since", 1, "ZonedDateTime.prototype.since"),
    unsupported_method("round", 1, "ZonedDateTime.prototype.round"),
    unsupported_method("equals", 1, "ZonedDateTime.prototype.equals"),
    unsupported_method("toLocaleString", 0, "ZonedDateTime.prototype.toLocaleString"),
    unsupported_method("toString", 0, "ZonedDateTime.prototype.toString"),
    unsupported_method("toJSON", 0, "ZonedDateTime.prototype.toJSON"),
    unsupported_method("valueOf", 0, "ZonedDateTime.prototype.valueOf"),
    unsupported_method("startOfDay", 0, "ZonedDateTime.prototype.startOfDay"),
    unsupported_method("getTimeZoneTransition", 1, "ZonedDateTime.prototype.getTimeZoneTransition"),
    unsupported_method("toInstant", 0, "ZonedDateTime.prototype.toInstant"),
    unsupported_method("toPlainDate", 0, "ZonedDateTime.prototype.toPlainDate"),
    unsupported_method("toPlainTime", 0, "ZonedDateTime.prototype.toPlainTime"),
    unsupported_method("toPlainDateTime", 0, "ZonedDateTime.prototype.toPlainDateTime"),
    Entry::new(EntryKey::Name(""), EntryValue::Text("Temporal.ZonedDateTime"), Attributes::TAG).symbol(Symbol::ToStringTag),
];

pub const ZONED_DATE_TIME: Constructor = constructor("ZonedDateTime", 2, |cx, _| Err(cx.unsupported("ZonedDateTime")),
    ZONED_DATE_TIME_STATICS, ZONED_DATE_TIME_PROTOTYPE);
