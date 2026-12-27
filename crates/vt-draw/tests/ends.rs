//! A program that draws on its main thread must end clean. This starts itself once more and looks at how that ends.
use vt_draw::{render, Align, Colour, Font, R};

fn main() {
    if std::env::args().any(|a| a == "child") {
        let i = render(80., 24., 1.5, |c| { c.fill(R::new(0., 0., 80., 24.), 6., Colour::hex(0x306ee2)); c.text("Ends", &Font::new(13., 500), R::new(8., 0., 72., 24.), Colour::WHITE, Align::Left); });
        assert_eq!(i.w(), 120);
        // A thread of its own that ends before the program does.
        assert!(std::thread::spawn(|| render(8., 8., 1., |c| c.fill(R::new(0., 0., 8., 8.), 0., Colour::WHITE)).pixel(4, 4) == [255; 4]).join().unwrap());
        return;
    }
    let end = std::process::Command::new(std::env::current_exe().unwrap()).arg("child").status().unwrap();
    assert_eq!(end.code(), Some(0), "it ended with {end}");
    println!("test a_program_that_draws_on_its_main_thread_ends_clean ... ok");
}
