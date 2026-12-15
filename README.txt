TB371FC Flash v1.2.0 / Windows x64
https://github.com/arkinu19/TB371FC-Flash

ZIP 전체를 같은 폴더에 푼 뒤 실행하세요. tools와 driver 폴더를 옮기거나 삭제하지 마세요.

Flash 탭의 GitHub 펌웨어 목록을 앱 실행 시와 90초마다 갱신합니다. 수동 새로고침도 가능합니다.
기존 ZIP은 목록을 온라인에서 확인한 뒤 로컬에서 검증해 설치할 수 있습니다.
커널 EDL 4종은 Android에서 USB 디버깅을 승인하고 사용하세요. 수동 9008은 지원하지 않습니다.
R9.3용은 OneUI9-Original #1과 OneUI9-KSU-Original #13입니다. R10용은 OneUI9-Optimized #18과 OneUI9-KSU-Optimized #17입니다.
현재 부팅 정보와 일치하는 A 슬롯의 boot_a, vbmeta_a만 교체합니다. OTA 작업을 마친 뒤 진행하세요.
새 펌웨어는 GitHub 릴리스에 tb371fc-flash-v1.json 및 모든 ZIP 조각이 올라오면 추가됩니다.
게시 방법은 https://github.com/arkinu19/TB371FC-OneUI9/tree/main/flasher 에서 확인하세요.

ADB, Fastboot, EDL 9008 연결 상태를 약 1초마다 확인합니다. 잠금과 해제 작업 중에는 자동 확인을 잠시 멈춥니다.
9008 드라이버가 없으면 상단의 '9008 드라이버 설치'를 누르고 관리자 권한을 승인하세요.
기기가 없을 때는 Windows에 등록된 드라이버를 확인합니다. 외부에서 설치했다면 '기기 확인'으로 즉시 갱신할 수 있습니다.
드라이버가 준비되어야 플래싱을 시작할 수 있습니다. 다운로드와 검증은 따로 진행할 수 있습니다.

플래싱 전 데이터를 백업하고 다른 Android 기기를 모두 분리하세요. 작업 중에는 케이블과 USB 포트를 바꾸지 마세요.
승인된 TB371FC는 ADB로 EDL 모드에 진입합니다. 전환 전후 USB 위치가 달라도 진행합니다.
9008 장치 한 대만 연결하세요. 전송 직전에 선택한 장치를 다시 확인합니다.
ADB 승인이 없으면 화면 안내에 따라 수동으로 연결하세요. 수동 9008에서는 모델을 자동 확인할 수 없습니다.
대상 TB371FC 한 대만 연결했는지 확인하고 화면에 표시되는 COM 포트를 30초 안에 승인하세요. 확인하지 않으면 전송하지 않습니다.

9008 연결은 최대 90초 기다립니다. 로더 전송이 60초를 넘으면 파티션 쓰기를 시작하지 않습니다.
파티션을 쓰는 동안 60초간 진행률 변화가 없으면 경고를 표시합니다. 경고가 떠도 USB를 뽑거나 강제 종료하지 마세요.
도구가 종료되고 성공 기록이 확인된 경우에만 완료로 표시합니다. 실패하거나 결과가 불분명하면 저장 폴더의 flash-*.log를 확인하세요.
전송 완료 후에도 실제 부팅 상태는 기기에서 확인해야 합니다.

최초 설치 때 ZIP을 검증하고 압축을 풉니다. 변경이 없는 prepared-* 폴더는 다음 설치에서 재사용합니다. 펌웨어에 포함된 Windows 실행 파일을 사용하지 않습니다.
순정 커널 복원은 Android USB 디버깅 승인이 필요합니다. 전체 설치나 순정 ZUI
복구에는 데이터 삭제 위험이 있습니다. 장치에 쓰기 전 기존 ROM의 안내를 확인하세요.

Extract the entire ZIP. The GitHub list refreshes at startup and every 90 seconds.
Kernel EDL requires Android with authorized USB debugging and a recognized, locked slot A boot chain.
R9.3 uses Original #1 or KSU-Original #13. R10 uses Optimized #18 or KSU-Optimized #17. Finish pending updates first. Manual 9008 is disabled for these kernels.
Use Refresh to check sooner. Downloaded firmware cannot supply Windows tool executables.
Back up your data and disconnect all other Android devices. Keep the same USB port throughout.
Install the 9008 driver before flashing. Manual mode cannot identify the model. Confirm the correct COM port within 30 seconds.
The 9008 wait is 90 seconds. The loader has a 60-second limit before partition writing begins.
During a write, a 60-second stall triggers a warning only. Keep USB connected and do not force quit.
Check flash-*.log if the result is uncertain, and check boot on the tablet after a successful transfer.

Bundled components
Android platform tools and libraries, Qualcomm USB driver and EDL tools, the TB371FC loader and libwinpthread are supplied separately from the Rust source.
The source repository lists the bundled files and build instructions.
