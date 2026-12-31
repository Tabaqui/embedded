use defmt::{Debug2Format, error, info};
use esp_bootloader_esp_idf::partitions::FlashStorage;
use esp_hal::peripherals::FLASH;

const ADDR: u32 = 0x3F_F000; // последний сектор 4 КБ для грубого теста

fn load_u8(flash: &mut FlashStorage<'_>) {
    let mut buf = [0u8; 2];
    let _ = flash.read(ADDR, &mut buf); // если метод другой — подскажет компилятор
    info!("read buf[0] {:?}, buf[1] {:?}", buf[0], buf[1]);
}

fn save_u8(flash: &mut FlashStorage<'_>, val: u8) {
    let mut sector = [0u8; 4096];
    // let _ = flash.read(ADDR, &mut sector);
    sector[0] = val;
    // let _ = flash.erase(ADDR, ADDR + 4096);
    let w_r = flash.write(ADDR, &sector);

    match w_r {
        Ok(_) => {
            info!("WG!!");
        }
        Err(e) => {
            error!("EWG. {:?}", Debug2Format(&e));
        }
    }
}

#[embassy_executor::task]
pub async fn storage_task(flash: FLASH<'static>) {
    info!("STORAGE TASK");
    let mut storage = FlashStorage::new(flash);
    // save_u8(&mut storage, 3);
    load_u8(&mut storage);
}
