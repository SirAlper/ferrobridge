//! `tests/fixtures/keeps_nothing`: classes that can hold an address are bound with a promise in
//! `ferrobridge.toml`. All arguments are gone before the objects are used again.

use ferrobridge_e2e::keeps_nothing::{
    Buffer, Gauge, Label, Log, Sample, Watcher, append, make_listener,
};

#[test]
fn a_class_that_owns_its_memory() -> ferrobridge::Result<()> {
    let mut buffer = Buffer::new_noargs()?;
    {
        let sample = Sample::new(1.5)?;
        buffer.push(&sample)?;
        append(buffer.pin_mut(), &sample)?;
        buffer.push_value(&2.0)?;
    }
    assert_eq!(buffer.sum()?, 5.0);
    let copy = Buffer::new_Buffer(&buffer)?;
    let doubled = buffer.doubled()?;
    drop(buffer);
    assert_eq!(copy.sum()?, 5.0);
    assert_eq!(doubled.sum()?, 10.0);
    Ok(())
}

#[test]
fn a_class_that_copies_into_its_implementation() -> ferrobridge::Result<()> {
    let text = String::from("a text that does not fit into the object itself");
    let label = Label::new(&text)?;
    drop(text);
    assert!(label.text()?.starts_with("a text"));
    Ok(())
}

#[test]
fn a_handed_out_subclass_that_copies() -> ferrobridge::Result<()> {
    let mut listener = {
        let first = Sample::new(1.0)?;
        make_listener(&first)?.expect("make_listener never returns null")
    };
    assert_eq!(listener.last()?, 1.0);
    let second = Sample::new(2.0)?;
    listener.on(&second)?;
    drop(second);
    assert_eq!(listener.last()?, 2.0);
    Ok(())
}

#[test]
fn one_borrowed_parameter() -> ferrobridge::Result<()> {
    let mut log = Log::new()?;
    let sample = Sample::new(3.0)?;
    log.note(&sample)?;
    drop(sample);
    assert_eq!(log.total()?, 3.0);
    Ok(())
}

#[test]
fn the_object_itself_is_borrowed() -> ferrobridge::Result<()> {
    let snapshot = Gauge::new(4.0)?.snapshot()?;
    assert_eq!(snapshot.value()?, 4.0);
    Ok(())
}

#[test]
fn a_class_whose_keeping_method_is_left_out() -> ferrobridge::Result<()> {
    assert!(!Watcher::new()?.watching()?);
    Ok(())
}
