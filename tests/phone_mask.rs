use proprob::ui::mask_number;

#[test]
fn hides_three_or_four_middle_digits() {
    assert_eq!(mask_number("93701234567"), "937••••4567");
    assert_eq!(mask_number("+447123456789"), "+4471••••6789");
    assert_eq!(mask_number("1234567"), "12•••67");
    assert_eq!(mask_number("123456"), "123456");
}
