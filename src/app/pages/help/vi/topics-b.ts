import { HelpTopicSource } from '../help-model';

/** Vietnamese Help topics (docs/I18N.md "Help"), by topic id. */
export const VI_TOPICS_B: Partial<Record<string, HelpTopicSource>> = {
  // ────────────────────────────────────────────────── Accounts and data
  accounts: {
    id: 'accounts',
    title: 'Tài khoản Claude',
    icon: 'user',
    group: 'data',
    summary:
      'Chạy phiên bằng nhiều tài khoản Claude, xem mỗi gói còn lại bao nhiêu, và đổi sang tài khoản khác khi một tài khoản chạm giới hạn.',
    intro:
      'Mother Claude có thể chạy phiên bằng nhiều tài khoản Claude cùng lúc. Khi một tài khoản chạm giới hạn, bạn làm tiếp bằng tài khoản khác. **Tài khoản** có ba thẻ: **Tài khoản**, **Mức dùng** và **Thay đổi gần đây**; các bản sao lưu của chúng nằm ở **Bản sao lưu**. Khi chỉ có tài khoản Mặc định, ứng dụng không hiện nhãn hay ô chọn tài khoản nào.',
    keywords: [
      'gói đăng ký',
      'giới hạn',
      'đăng nhập',
      'đăng nhập lại',
      'đổi tài khoản',
      'chuyển tài khoản',
      'nhiều tài khoản',
      'thư mục',
      'cho phép sao chép',
      'mức dùng gói',
      'hạn mức',
      'giới hạn tốc độ',
      'plugin hooks',
    ],
    sections: [
      {
        heading: 'Ba loại tài khoản',
        terms: [
          {
            term: 'Mặc định',
            text: 'Tài khoản mà Claude Code trên máy tính này đang dùng. Bạn có thể đổi tên, nhưng không gỡ bỏ được.',
          },
          {
            term: 'Tài khoản token',
            text: 'Một gói đăng ký khác, làm việc trên cùng các dự án và cuộc trò chuyện (**Dùng chung dữ liệu, tài khoản khác**, nên dùng). Mother Claude lấy token của nó bằng `claude setup-token`.',
          },
          {
            term: 'Tài khoản thư mục',
            text: 'Một thiết lập Claude Code riêng (**Thư mục riêng**) với cài đặt, plugin, máy chủ MCP, cuộc trò chuyện và thông tin đăng nhập của riêng nó, ví dụ `~/.claude-work`.',
          },
        ],
        tips: [
          'Chọn tài khoản token để dùng chung mọi thứ, hoặc tài khoản thư mục để tách hẳn công việc và việc cá nhân.',
        ],
        links: [{ label: 'Mở Tài khoản', path: '/accounts' }],
      },
      {
        heading: 'Tài khoản, từng thẻ một',
        terms: [
          {
            term: 'Tài khoản',
            text: 'Mỗi tài khoản với loại, trạng thái đăng nhập, các phiên, mức dùng gói và dòng **Phiên bắt đầu ở nơi khác** của nó; tiếp theo là **Mặc định**, **Theo dự án**, **Sao chép để Tiếp tục trên** và các mục **Chuyển và sao chép** mới nhất (**Xem tất cả** mở **Thay đổi gần đây**).',
          },
          {
            term: 'Mức dùng',
            text: 'Gói của mỗi tài khoản còn lại bao nhiêu, mức dùng được đọc thường xuyên đến đâu, và các giới hạn tốc độ mà các nhóm gặp.',
          },
          {
            term: 'Bản sao lưu',
            text: 'Bản sao lưu được mã hóa các cuộc trò chuyện của từng tài khoản, việc kéo về từ các máy tính khác của bạn, kho lưu trữ và cặp thư mục.',
          },
          {
            term: 'Thay đổi gần đây',
            text: 'Mọi lần di chuyển, sao chép, sao lưu, khôi phục, kéo về và xóa, mới nhất trước, kèm **Hoàn tác** khi còn có thể.',
          },
        ],
        links: [
          { label: 'Xem “Bản sao lưu”', path: '/help/backup' },
          { label: 'Xem “Di chuyển, sao chép và xóa”', path: '/help/move-data' },
        ],
      },
      {
        heading: 'Thêm tài khoản token',
        where: 'desktop',
        steps: [
          'Mở **Tài khoản** và nhấn **Thêm tài khoản**.',
          'Chọn **Dùng chung dữ liệu, tài khoản khác** rồi nhấn **Tiếp**.',
          'Điền **Tên** và chọn **Màu**, rồi nhấn **Thêm tài khoản**.',
          'Nhấn **Đăng nhập để lấy token**.',
          'Chọn nơi mở trang đăng nhập: một cửa sổ Chrome ẩn danh (nên dùng), **Mở trong trình duyệt**, **Mở trong Chrome** hoặc **Sao chép liên kết**.',
          'Đăng nhập bằng tài khoản Claude bạn muốn dùng, rồi cho phép.',
          'Dán mã mà trang hiện ra vào **Mã từ trình duyệt** và nhấn **Gửi mã**.',
          'Khi thấy báo token đã được lưu, nhấn **Xong**.',
        ],
        tips: [
          'Cửa sổ ẩn danh giúp tránh việc một trình duyệt đã đăng nhập sẵn tài khoản Claude khác cho phép nhầm tài khoản.',
          'Đã có token? Nhấn **Tôi đã có token — dán vào**.',
        ],
      },
      {
        heading: 'Thêm tài khoản thư mục',
        where: 'desktop',
        steps: [
          'Nhấn **Thêm tài khoản**.',
          'Chọn **Thư mục riêng** rồi nhấn **Tiếp**.',
          'Điền **Tên**. **Thư mục** đã gợi ý sẵn một thư mục; nếu thư mục chưa có, nó sẽ được tạo mới.',
          'Nhấn **Thêm tài khoản**.',
          'Nhấn **Đăng nhập ngay**. Trình duyệt mặc định của bạn sẽ mở trang đăng nhập.',
          'Đăng nhập, rồi dán mã vào **Mã từ trình duyệt** và nhấn **Gửi mã**.',
          'Nhấn **Xong**.',
        ],
        tips: [
          'Nếu trình duyệt mở nhầm tài khoản Claude, hãy dùng cửa sổ Chrome ẩn danh hoặc **Sao chép liên kết**.',
        ],
      },
      {
        heading: 'Đăng nhập lại',
        where: 'desktop',
        points: [
          'Nhấn **Đăng nhập** ở dòng của tài khoản, hoặc **Lấy token** / **Token mới** với tài khoản token. Trong **Quản lý** cũng có **Đăng nhập lại** và **Kiểm tra lại đăng nhập**.',
          'Dòng của mỗi tài khoản cho biết khi nào phiên đăng nhập của nó hết hạn: Claude Code kết thúc một lần đăng nhập qua trình duyệt sau 30 ngày, còn token dùng được một năm kể từ khi tạo. Từ một tuần trước đó, dòng này chuyển sang màu hổ phách và **Hộp thư** cũng báo.',
          'Mỗi lúc chỉ chạy một lần đăng nhập. **Hủy** sẽ dừng lần đó.',
          'Nếu lần này bạn đăng nhập vào một tài khoản Claude khác với lần trước, hoặc trùng với tài khoản Claude của một tài khoản khác, sẽ có cảnh báo. Nhấn **Giữ** nếu đúng là vậy, hoặc **Đăng nhập lại**.',
        ],
        notes: [
          'Token và thông tin đăng nhập chỉ nằm trên máy tính đã tạo ra chúng. Trên máy tính khác, tài khoản cần đăng nhập riêng.',
        ],
      },
      {
        heading: 'Phiên bắt đầu ở nơi khác, theo tài khoản',
        points: [
          'Dòng của mỗi tài khoản trên trang **Tài khoản** cho biết Mother Claude có trả lời và nhắn tin được cho các phiên bạn bắt đầu dưới tài khoản đó trong terminal, VS Code hay JetBrains không: **Phiên bắt đầu ở nơi khác: đang bật** hoặc **Phiên bắt đầu ở nơi khác: đang tắt**.',
          'Trong ứng dụng máy tính, dòng đó mở **Phiên bắt đầu ở nơi khác**, nơi cài và gỡ plugin cho mọi tài khoản.',
          'Tài khoản thư mục giữ plugin trong thư mục riêng của nó, nên nó có một dòng riêng ở đó.',
          'Tài khoản token không có dòng này: các phiên của nó dùng plugin của tài khoản Mặc định.',
        ],
        links: [
          { label: 'Mở Phiên bắt đầu ở nơi khác', path: '/elsewhere' },
          { label: 'Xem “Phiên bắt đầu ở nơi khác”', path: '/help/foreign-sessions' },
        ],
      },
      {
        heading: 'Chọn tài khoản cho từng việc',
        steps: [
          'Mở **Tài khoản**.',
          'Ở **Mặc định**, đặt **Phiên mới chạy bằng** và **API chạy bằng**.',
          'Cho riêng một dự án: ở **Theo dự án**, nhập thư mục của nó vào **Thư mục dự án**, chọn **Tài khoản** và nhấn **Thêm**.',
        ],
        points: [
          'Thư mục con trong dự án cũng được tính; thư mục khớp dài nhất sẽ được ưu tiên.',
          '**Phiên mới** sẽ bắt đầu bằng tài khoản đó, và bạn có thể đổi ngay tại đó ở **Chạy dưới tài khoản**.',
        ],
      },
      {
        heading: 'Chuyển một phiên sang tài khoản khác',
        intro:
          'Với phiên do Mother Claude chạy, cuộc trò chuyện vẫn tiếp diễn như cũ, ngay trên trang đó.',
        steps: [
          'Mở menu **⋮** của phiên.',
          'Chọn **Đổi tài khoản…**.',
          'Chọn tài khoản.',
          'Nếu Claude đang làm việc, chọn **Sau lượt này** hoặc **Ngay** ở **Khi nào**.',
          'Nhấn nút **Chuyển sang …** (nút có ghi tên tài khoản).',
        ],
        points: [
          'Lần chuyển đang chờ hết lượt sẽ hiện một dòng kèm nút **Hủy**.',
          'Các tác vụ nền của phiên sẽ dừng. Nếu tài khoản kia có thư mục riêng, cuộc trò chuyện được chuyển sang đó trước (lần đầu tiên, ứng dụng sẽ hỏi: **Cho phép và tiếp tục**).',
          'Phiên bắt đầu ở nơi khác không thể đổi tài khoản khi nó vẫn đang chạy ở đó: khi ấy, nút này tiếp tục phiên trên tài khoản kia.',
        ],
      },
      {
        heading: 'Tiếp tục trên tài khoản khác',
        intro: 'Bạn nhận một bản sao để điều khiển bằng tài khoản kia; bản gốc vẫn giữ nguyên.',
        steps: [
          'Mở menu **⋮** của phiên.',
          'Chọn **Tiếp tục trên tài khoản khác…**.',
          'Chọn **Tài khoản**.',
          'Nhấn nút **Tiếp tục trên …** (nút có ghi tên tài khoản).',
        ],
        points: [
          'Lần sao chép đầu tiên vào một tài khoản có thư mục riêng sẽ hỏi trước: **Sao chép và tiếp tục**, hoặc **Để sau**.',
        ],
      },
      {
        heading: 'Cho phép sao chép giữa hai tài khoản',
        steps: [
          'Mở **Tài khoản** và tìm **Sao chép để Tiếp tục trên**.',
          'Ở **Cho phép sao chép**, chọn một cặp (từ → đến).',
          'Nhấn **Cho phép**.',
        ],
        points: [
          'Mỗi cặp chỉ có tác dụng theo một chiều. **Thu hồi** sẽ rút lại.',
          'Quyền này áp dụng cho các bản sao mà **Tiếp tục trên** tạo ra và các lần di chuyển mà **Chuyển tài khoản** thực hiện.',
        ],
      },
      {
        heading: 'Khi một tài khoản chạm giới hạn',
        points: [
          'Danh sách Phiên và trang của phiên sẽ báo điều này, và gợi ý một tài khoản khác còn dư hạn mức: **Chuyển sang** tài khoản đó, **Tiếp tục trên** tài khoản đó, hoặc **Chọn một tài khoản**.',
          '**Để sau** sẽ ẩn gợi ý cho đến khi giới hạn được đặt lại.',
          'Mức dùng gói của từng tài khoản hiện ở dòng của nó trên trang **Tài khoản**, và đầy đủ ở thẻ **Mức dùng**. Mức dùng của tài khoản token chỉ hiện sau khi đã có phiên chạy bằng tài khoản đó.',
        ],
      },
      {
        heading: 'Tạm dừng trước khi giới hạn cắt ngang công việc',
        intro:
          'Mother Claude có thể dừng công việc của một tài khoản ngay trước khi hết hạn mức, và cho chạy tiếp sau khi giới hạn được đặt lại.',
        steps: [
          'Mở **Cài đặt › Giới hạn sử dụng**.',
          'Giữ **Tạm dừng các phiên khi gần chạm giới hạn sử dụng** ở trạng thái bật, và đặt **Tạm dừng ở mức** (90 % nếu bạn không đổi).',
        ],
        points: [
          'Khi giới hạn 5 giờ hoặc hằng tuần của một tài khoản chạm mức đó, các phiên đang làm việc của tài khoản dừng ở một điểm an toàn: phiên do Mother Claude chạy dừng ngay (cả các tác tử chạy nền của nó), phiên mở ở nơi khác dừng ở lần gọi công cụ kế tiếp. Giới hạn hằng tuần theo mô hình chỉ dừng các phiên dùng mô hình đó. Các cuộc trò chuyện của HTTP API được để yên: ứng dụng của chúng tự gửi từng yêu cầu.',
          'Một phiên **Đã hẹn tiếp tục** (một lần đánh thức của `/loop` hoặc một công việc theo lịch) được giữ lại: nếu lần chạy của nó đến trong lúc tài khoản đang tạm dừng, lượt nó bắt đầu bị dừng ngay và sẽ chạy tiếp cùng các phiên khác.',
          'Việc mỗi phiên đang làm được lưu lại. Một phút sau khi giới hạn được đặt lại, mỗi phiên được nhắn tiếp tục đúng chỗ đã dừng, kể cả khi Mother Claude đã bị đóng trong lúc đó.',
          'Nếu lúc đó Mother Claude không liên lạc được với một phiên (chẳng hạn thư mục của nó không còn), phiên đó vẫn tạm dừng riêng, giữ những gì đã dừng và các tin nhắn đã giữ, và trang của nó cho biết lý do: nhấn **Tiếp tục**, hoặc gửi cho nó một tin nhắn, khi liên lạc được với nó. Một tin nhắn đã giữ mà **Bỏ lần tạm dừng** không trao được cho phiên cũng vậy. **Cài đặt › Giới hạn sử dụng** liệt kê phiên đó là **vẫn tạm dừng**; nút **Bỏ lần tạm dừng** của nó trao những gì nó giữ cho phiên, và khi không liên lạc được thì hỏi trước: chỉ **Bỏ tin nhắn và bỏ lần tạm dừng** mới bỏ các tin nhắn đó.',
          'Các tin nhắn bạn gửi cho một phiên do Mother Claude chạy trong lúc nó làm việc, còn đang chờ sau lượt của nó, cũng được giữ lại và đến với phiên cùng lúc chạy tiếp. Nếu một trong số đó có hình ảnh, hoặc đến từ một thiết bị không được phép thực hiện thao tác nguy hiểm, thì thay vào đó tất cả vẫn nằm trong hàng chờ.',
          'Một biểu ngữ phía trên mọi trang nêu tên các phiên đang tạm dừng (⏸ công việc đã dừng, 🕑 một lần chạy theo lịch đang chờ) và cho biết lúc chúng chạy tiếp. Nút **Chạy tiếp ngay** của nó (**Chạy tiếp tất cả** khi nó đã tạm dừng nhiều phiên) cho tất cả chạy lại ngay; **Đừng chạy tiếp** giữ chúng dừng đến khi bạn cho chạy.',
          'Trong danh sách, mỗi phiên hiện **Tạm dừng đến …**, và trang của nó cho biết lý do: **Cho phiên này chạy tiếp** ở đó chỉ cho riêng phiên ấy chạy tiếp, các phiên khác vẫn tạm dừng.',
          'Tin nhắn bạn gửi cho một phiên đang tạm dừng vẫn được gửi đi: sau đó phiên đó không bị dừng nữa, một phiên bạn khởi động hoặc tiếp tục trong lúc này cũng vậy. Trong lúc này, các nhóm không khởi động phiên vai trò nào trên tài khoản đó.',
          'Tắt **Tự chạy tiếp sau khi giới hạn được đặt lại** để tự tay cho chạy tiếp, hoặc tắt **Cả các phiên mở ở nơi khác** để chỉ tạm dừng các phiên do Mother Claude chạy.',
        ],
        links: [{ label: 'Mở Cài đặt', path: '/settings' }],
      },
      {
        heading: 'Mỗi gói còn lại bao nhiêu',
        points: [
          '**Tài khoản › Mức dùng** hiện, trong **Còn lại bao nhiêu**, các khung của từng tài khoản (khung 5 giờ và các khung theo tuần) cùng thời điểm đặt lại, mức dùng thêm nếu có, lúc mức dùng được đọc và số phiên của tài khoản đó đang chạy.',
          '**Làm mới** đọc lại mức dùng của một tài khoản ngay lúc đó.',
          'Tài khoản token không tự đọc được gói của nó: mức dùng chỉ hiện sau khi có phiên chạy bằng tài khoản đó.',
          'Thanh đo mức dùng gói ở đầu trang **Phiên** mở trang này, còn thẻ **Thông tin** của một phiên hiện gói của tài khoản mà phiên đó dùng.',
          '**Giới hạn tốc độ mà các nhóm gặp** liệt kê các giới hạn tốc độ gần nhất mà Claude báo cho các phiên của nhóm; **Nhóm › Công suất** cho biết những phiên vai trò nào đang chờ một khung thời gian.',
        ],
        links: [{ label: 'Mở Mức dùng', path: '/accounts/usage' }],
      },
      {
        heading: 'Tần suất đọc mức dùng',
        steps: [
          'Mở **Tài khoản › Mức dùng** trong ứng dụng máy tính.',
          'Trong **Cách đọc mức dùng**, chọn tần suất ở **Đọc mức dùng mỗi**: **Mỗi 3 phút**, **Mỗi 5 phút (khuyên dùng)**, **Mỗi 10 phút** hoặc **Chỉ thủ công**.',
        ],
        points: [
          'Ứng dụng đọc theo nhịp đó khi có bảng điều khiển đang mở và một phiên đang hoạt động, và 30 phút một lần khi không có gì hoạt động.',
          'Khi bật **Tạm dừng các phiên khi gần chạm giới hạn sử dụng**, mức dùng còn được đọc khi các phiên đang làm việc mà không có bảng điều khiển nào mở, và mỗi phút khi một giới hạn còn cách mức tạm dừng không quá 10 điểm.',
          'Với **Chỉ thủ công**, mức dùng được đọc khi bạn nhấn **Làm mới**, hoặc bởi một phiên do Mother Claude chạy khi có bảng điều khiển kết nối hay khi chạm giới hạn.',
          'Điện thoại hiện cài đặt này; bạn đổi nó trong ứng dụng máy tính.',
        ],
      },
      {
        heading: 'Đổi tên hoặc gỡ bỏ tài khoản',
        steps: [
          'Nhấn **Quản lý** ở dòng của tài khoản.',
          'Để đổi tên, sửa **Tên** rồi nhấn **Lưu**.',
          'Để gỡ bỏ, nhấn nút **Gỡ bỏ …** có tên tài khoản, rồi nhấn **Gỡ bỏ** (hoặc **Giữ lại**).',
        ],
        points: [
          'Gỡ bỏ chỉ làm ứng dụng quên tài khoản. Thư mục và thông tin đăng nhập Claude của nó vẫn còn; token thì bị xóa.',
          'Không thể gỡ bỏ một tài khoản khi các phiên do Mother Claude khởi chạy, hoặc API, vẫn đang dùng nó.',
          'Việc gỡ bỏ làm trong ứng dụng máy tính; điện thoại chỉ đổi tên được.',
        ],
      },
      {
        heading: 'Trên điện thoại',
        points: [
          'Điện thoại có thể đổi tên tài khoản, đặt mặc định, cho phép hoặc thu hồi quyền sao chép, di chuyển dữ liệu, xem mỗi gói còn lại bao nhiêu, chọn tài khoản cho phiên mới, và tiếp tục hoặc chuyển tài khoản cho một phiên.',
          'Thêm tài khoản, đăng nhập, token, gỡ bỏ, plugin và tần suất đọc mức dùng thì làm trong ứng dụng máy tính.',
        ],
      },
    ],
  },
  'move-data': {
    id: 'move-data',
    title: 'Di chuyển, sao chép và xóa',
    icon: 'move',
    group: 'data',
    summary: 'Di chuyển hoặc sao chép cuộc trò chuyện, dự án và tùy chỉnh; xóa chúng; hoàn tác.',
    intro:
      'Di chuyển hoặc sao chép bao nhiêu cuộc trò chuyện cũng được, cả dự án, hoặc mọi thứ của một tài khoản: giữa các tài khoản, và vào hoặc ra khỏi một kho lưu trữ. Mỗi lần di chuyển đều được kiểm tra trước và có thể hoàn tác trong bảy ngày.',
    keywords: [
      'chuyển',
      'di chuyển',
      'sao chép',
      'xóa',
      'hoàn tác',
      'lịch sử',
      'tùy chỉnh',
      'kỹ năng',
      'tệp',
      'thư mục',
      'đã xóa gần đây',
    ],
    sections: [
      {
        heading: 'Di chuyển hoặc sao chép',
        intro:
          'Bắt đầu từ **Chuyển hoặc sao chép dữ liệu…** ở dòng của một tài khoản trên trang **Tài khoản**, từ **Di chuyển hoặc sao chép…** trong menu **⋮** của một phiên, hoặc từ **Chọn** trên danh sách Phiên.',
        steps: [
          'Chọn **Từ** và **Đến**.',
          'Ở **Nội dung**, chọn **Tất cả**, **Dự án**, **Cuộc trò chuyện** hoặc **Tùy chỉnh**, rồi đánh dấu những gì cần lấy.',
          'Ở **Cách thức**, chọn **Sao chép** hoặc **Di chuyển**.',
          'Nhấn **Kiểm tra việc nó sẽ làm**.',
          'Đọc **Những gì được chuyển** và **Đã bỏ qua**.',
          'Nhấn nút ghi rõ thao tác, ví dụ **Di chuyển 3 cuộc trò chuyện**.',
        ],
        tips: [
          '**Đồng thời tin cậy thư mục của chúng cho** tài khoản đích sẽ chuyển cả quyền tin cậy thư mục của Claude Code sang.',
        ],
      },
      {
        heading: 'Sao chép tùy chỉnh',
        points: [
          'Ở **Nội dung › Tùy chỉnh**, đánh dấu bất kỳ mục nào trong **Bộ nhớ** (CLAUDE.md), **Cài đặt**, **Kỹ năng**, **Tác tử**, **Lệnh**, **Kiểu đầu ra**, **Phím tắt**, **Máy chủ MCP** và **Lịch sử lời nhắc**.',
          'Tùy chỉnh chỉ được sao chép, không bao giờ bị di chuyển, và chỉ giữa các tài khoản có thư mục khác nhau. Plugin không bao giờ được sao chép.',
          '**Cài đặt**, **Máy chủ MCP** và quyền tin cậy thư mục cần ứng dụng máy tính, hoặc một thiết bị được phép làm thao tác nguy hiểm.',
        ],
      },
      {
        heading: 'Xóa cuộc trò chuyện hoặc dự án',
        steps: [
          'Chọn **Xóa…** trong menu **⋮** của một phiên, trong menu của một dự án, hoặc nhấn **Chọn** rồi **Xóa N…**.',
          'Kiểm tra **Những gì được chuyển** và **Đã bỏ qua**.',
          'Giữ dấu chọn ở **Giữ bản sao trong 7 ngày để có thể hoàn tác**.',
          'Nhấn nút ghi rõ thao tác xóa, ví dụ **Xóa 2 cuộc trò chuyện**.',
        ],
        notes: [
          'Việc xóa luôn cần ứng dụng máy tính, hoặc một thiết bị được phép làm thao tác nguy hiểm. Cuộc trò chuyện đang chạy sẽ bị bỏ qua.',
          'Các tệp tạm của Claude Code thuộc cuộc trò chuyện, như bản sao những hình ảnh bạn đã gửi, cũng bị xóa theo. Hoàn tác sẽ đưa chúng trở lại.',
        ],
      },
      {
        heading: 'Thay đổi gần đây',
        intro:
          '**Tài khoản › Thay đổi gần đây** liệt kê mọi thay đổi với dữ liệu của bạn, mới nhất trước: các lần di chuyển và sao chép giữa các tài khoản, sao lưu, khôi phục, kéo về và xóa, mỗi mục kèm kết quả của nó.',
        points: [
          'Các nút lọc chỉ hiện một loại: **Tất cả**, **Chuyển và sao chép**, **Bản sao lưu** hoặc **Đã xóa**.',
          'Danh sách tự cập nhật khi một công việc bắt đầu hoặc kết thúc, từ bất kỳ thiết bị nào, và công việc đang chạy cho biết nó đã làm được đến đâu.',
          '**Chuyển và sao chép** trên trang **Tài khoản**, **Gần đây** trên trang **Bản sao lưu** và **Đã xóa gần đây** trên **Phiên › Dự án** liệt kê ba mục mới nhất; nút **Xem tất cả** của chúng mở danh sách này ở đúng loại đó.',
          'Các phiên đã chuyển giữa các máy tính của bạn nằm ở **Máy tính › Hoạt động**.',
        ],
        links: [{ label: 'Mở Thay đổi gần đây', path: '/accounts/changes' }],
      },
      {
        heading: 'Hoàn tác',
        steps: [
          'Tìm công việc đó trên **Tài khoản › Thay đổi gần đây**, hoặc trong danh sách ngắn ở nơi bạn đã bắt đầu nó.',
          'Nhấn **Hoàn tác**.',
          'Nhấn **Chạm lần nữa để hoàn tác**.',
        ],
        points: [
          'Bạn có thể hoàn tác trong bảy ngày; công việc ghi rõ hạn đến khi nào.',
          'Hoàn tác bị từ chối nếu một bản sao đã được tiếp tục sau đó: cuộc trò chuyện ấy đã đi tiếp.',
        ],
      },
      {
        heading: 'Tìm tệp của một cuộc trò chuyện',
        steps: [
          'Mở phiên và chọn thẻ **Thông tin**.',
          'Cạnh **Bản ghi**, nhấn **Hiện trong Finder** hoặc **Hiện trong File Explorer** (ứng dụng máy tính), hoặc **Sao chép đường dẫn**.',
        ],
      },
      {
        heading: 'Những gì bị từ chối, và vì sao',
        points: [
          'Cuộc trò chuyện đang chạy sẽ bị bỏ qua: hãy dừng nó trước.',
          'Khi Claude Code đang chạy trong thư mục của tài khoản đích, các tệp dùng chung sẽ không bị thay đổi. Hãy thoát các phiên đó rồi thử lại; lần sao chép chỉ thêm tệp mới thì vẫn chạy.',
          'Giữa tài khoản Mặc định và một tài khoản token thì không có gì để sao chép: chúng dùng chung một thư mục, nên **Di chuyển** chỉ đổi tài khoản sở hữu.',
          'Mỗi lúc chỉ chạy một thao tác di chuyển, sao chép, sao lưu hoặc khôi phục.',
        ],
      },
    ],
  },
  backup: {
    id: 'backup',
    title: 'Bản sao lưu',
    icon: 'cloud',
    group: 'data',
    summary:
      'Bản sao lưu được mã hóa trong thư mục bạn chọn, và cuộc trò chuyện của bạn trên máy tính thứ hai.',
    intro:
      'Mother Claude giữ bản sao mã hóa các cuộc trò chuyện của từng tài khoản trong một thư mục bạn chọn (iCloud Drive, Google Drive, OneDrive, một ổ đĩa), trên trang **Bản sao lưu**. Chỉ cụm mật khẩu của bạn mới mở được bản sao này. Chính thư mục đó đưa cuộc trò chuyện sang máy tính khác: sao lưu trên máy này, kéo về trên máy kia. Không có gì tự diễn ra: bạn tự sao lưu và kéo về, hoặc đặt lịch. Việc giữ mã nguồn của một dự án giống nhau trên hai máy tính nằm ở **Máy tính › Đồng bộ mã nguồn**.',
    keywords: [
      'sao lưu',
      'khôi phục',
      'kéo về',
      'đồng bộ',
      'cụm mật khẩu',
      'kho lưu trữ',
      'lưu trữ',
      'cặp thư mục',
      'máy tính thứ hai',
      'kéo thả',
      'cuộc trò chuyện',
      'mã hóa',
      'lịch sao lưu',
    ],
    sections: [
      {
        heading: 'Thiết lập',
        intro:
          'Cho đến khi có bản sao lưu đầu tiên, trang sẽ mở với **Thiết lập sao lưu trong ba bước**.',
        steps: [
          'Mở **Bản sao lưu**.',
          'Bước 1: nhấn một trong các thư mục gợi ý (iCloud Drive, Google Drive…), hoặc nhấn **Nhập thư mục…**, nhập đường dẫn đầy đủ vào **Thư mục sao lưu** rồi nhấn **Lưu**.',
          'Bước 2: nhấn **Đặt cụm mật khẩu…** và làm theo hộp thoại (xem bên dưới).',
          'Bước 3: nhấn **Sao lưu ngay**.',
        ],
        tips: [
          'iCloud Drive: nhấp chuột phải vào thư mục và chọn **Keep Downloaded** (luôn giữ bản tải về), để kéo về và khôi phục không bao giờ phải chờ. OneDrive: **Always keep on this device** (luôn giữ trên thiết bị này). Google Drive: dùng một thư mục trong My Drive (Drive của tôi).',
          'Về sau, thư mục, cụm mật khẩu và lịch nằm ở mục **Cài đặt** trên cùng trang này. Để ngừng sao lưu, hãy xóa trống ô thư mục rồi lưu.',
        ],
        links: [{ label: 'Mở Bản sao lưu', path: '/backups' }],
      },
      {
        heading: 'Tổng quan bản sao lưu',
        intro: '**Bản sao lưu của bạn** hiện mỗi tài khoản trên một hàng, từ trái sang phải:',
        terms: [
          {
            term: 'Máy Mac này (hoặc Máy PC này)',
            text: 'Tài khoản trên máy tính này, loại tài khoản và số phiên của nó đang chạy.',
          },
          {
            term: 'Đường nối ở giữa',
            text: 'Tình trạng sao lưu: **Đã sao lưu 2 giờ trước** màu xanh lá; **Chưa sao lưu**, hoặc bản sao lưu đã cũ quá hai lần chu kỳ đã đặt, màu vàng; sao lưu thất bại hoặc thiếu khóa, màu đỏ; **Đang xử lý…** khi đang sao lưu, kéo về hoặc khôi phục.',
          },
          {
            term: 'Bản sao lưu',
            text: 'Bản sao lưu của tài khoản, với **Sao lưu**, **Kéo về…**, **Khôi phục…**, **Sao lưu buộc…**, **Khôi phục cài đặt** và **Cuộc trò chuyện**.',
          },
          {
            term: 'Máy tính khác',
            text: 'Những máy tính khác cũng sao lưu vào đó, và thời điểm gần nhất chúng sao lưu.',
          },
        ],
        tips: [
          'Trên ứng dụng máy tính, bạn có thể kéo thả thay vì nhấn nút: một tài khoản vào phần bản sao lưu, một bản sao lưu vào một tài khoản, các cuộc trò chuyện vào một tài khoản. Thao tác kéo thả nào cũng có một nút làm điều tương tự.',
        ],
      },
      {
        heading: 'Đặt cụm mật khẩu',
        where: 'desktop',
        steps: [
          'Ở **Cụm mật khẩu**, nhấn **Đặt cụm mật khẩu…**.',
          'Nhấn **Tạo cụm mật khẩu**.',
          'Ghi lại cụm mật khẩu: nó chỉ hiện một lần.',
          'Đánh dấu **Tôi đã ghi lại**.',
          'Nhấn **Xong**.',
        ],
        tips: [
          '**Dùng cụm của tôi…** để dùng cụm của riêng bạn, dài ít nhất 12 ký tự: nhập vào **Cụm mật khẩu** và **Nhập lại**, rồi nhấn **Lưu vào Chuỗi khóa**.',
          '**Đổi…** để đặt cụm mới sau này.',
        ],
        notes: [
          'Không có cụm mật khẩu thì không ai đọc được bản sao lưu — kể cả bạn. Mother Claude không thể lấy lại cụm mật khẩu.',
        ],
      },
      {
        heading: 'Sao lưu',
        steps: [
          'Ở **Cài đặt › Lịch**, chọn tần suất trong **Sao lưu**: từ **Chỉ thủ công** đến **Mỗi 24 giờ**.',
          'Để sao lưu ngay, nhấn **Sao lưu ngay** cạnh **Bản sao lưu của bạn** (mọi tài khoản), hoặc **Sao lưu** trên bản sao lưu của một tài khoản.',
          'Hoặc, trên ứng dụng máy tính, kéo thả một tài khoản từ **Máy Mac này** (hoặc **Máy PC này**) vào phần bản sao lưu: tài khoản đó được sao lưu ngay.',
          'Xem kết quả ở **Gần đây** (**Xem tất cả** liệt kê mọi lần sao lưu, khôi phục và kéo về).',
        ],
        points: [
          'Bản sao lưu theo lịch sẽ chờ đến khi không phiên nào của tài khoản đó hoạt động trong mười phút. Phiên mà Claude đang làm việc sẽ bị bỏ qua cho đến khi rảnh; phiên đang rảnh vẫn được sao lưu dù vẫn còn mở.',
          'Khi một lần sao lưu kết thúc, một thông báo cho biết kết quả, và lý do nếu có phần bị bỏ qua.',
          '**Kéo về khi khởi động** sẽ kéo về lúc ứng dụng khởi động, khi không có phiên nào đang chạy.',
          'Thông tin đăng nhập và token không bao giờ được sao lưu: mỗi máy tính tự đăng nhập riêng.',
        ],
      },
      {
        heading: 'Kéo thả để mang cuộc trò chuyện về',
        where: 'desktop',
        steps: [
          'Trên bản sao lưu của một tài khoản, nhấn **Cuộc trò chuyện**. Danh sách cho thấy bản sao lưu có những gì, theo từng dự án.',
          'Xem từng cuộc trò chuyện so với tài khoản ở đây ra sao: **Chưa có trên máy tính này**, **Mới hơn trong bản sao lưu**, **Thay đổi ở cả hai** hoặc **Đã cập nhật**. **Có thể đưa về** hiện những cuộc sẽ thay đổi điều gì đó; **Tất cả** hiện mọi thứ.',
          'Đánh dấu những cuộc bạn muốn, hoặc không đánh dấu gì nếu chỉ kéo thả một cuộc.',
          'Kéo thả chúng vào đúng tài khoản của chúng (hàng của tài khoản, hoặc nhãn của nó phía trên danh sách): chúng về đây ngay.',
          'Hoặc kéo thả chúng vào một tài khoản khác: **Khôi phục…** sẽ mở cho tài khoản đó, với các cuộc trò chuyện ấy đã được đánh dấu.',
        ],
        points: [
          'Mang về như vậy là kéo về riêng những cuộc đó: bản mới hơn thay bản ở đây (bản cũ được giữ để hoàn tác), và khi xung đột thì cả hai bên đều được giữ.',
          'Nếu Claude Code sẽ lại xóa một cuộc trò chuyện ở lần dọn dẹp tới, **Kéo về…** sẽ mở ra trước để báo cho bạn biết.',
          'Không kéo thả: đánh dấu chúng rồi nhấn nhãn tài khoản phía trên danh sách.',
        ],
      },
      {
        heading: 'Khôi phục một bản sao lưu',
        steps: [
          'Trên bản sao lưu của một tài khoản, nhấn **Khôi phục…** (hoặc kéo thả bản sao lưu vào một tài khoản khác để khôi phục vào tài khoản đó).',
          'Chọn **Bản sao lưu của** và **Khôi phục vào**.',
          'Đánh dấu các phiên cần khôi phục. Những phiên chưa có ở đây được đánh dấu sẵn; mỗi phiên ghi rõ nó so với bản ở đây ra sao.',
          'Nhấn **Khôi phục N phiên**.',
        ],
        points: [
          'Phiên cũ sẽ có cảnh báo trước: Claude Code xóa các cuộc trò chuyện cũ hơn chu kỳ dọn dẹp của nó. Nhấn **Vẫn khôi phục** để tiếp tục.',
          'Để bản sao lưu được ưu tiên hơn các bản mà tài khoản đang có, đánh dấu **Buộc: thay các bản mà … đang có**. Việc này cần ứng dụng máy tính, hoặc một thiết bị được phép làm thao tác nguy hiểm.',
        ],
      },
      {
        heading: 'Kéo về cuộc trò chuyện của máy tính khác',
        steps: [
          'Nhấn **Kéo về…** (cạnh **Bản sao lưu của bạn** cho mọi tài khoản, hoặc trên bản sao lưu của một tài khoản), hoặc kéo thả một bản sao lưu vào đúng tài khoản của nó.',
          'Kiểm tra việc sẽ làm với từng phiên, ví dụ **Mới hơn trong bản sao lưu — thay bản ở đây, bản cũ được giữ để hoàn tác**, **Đã đổi ở cả hai nơi — giữ cả hai bản song song** hoặc **Đang chạy ở đây — bỏ qua**.',
          'Nhấn **Kéo về N phiên**.',
        ],
        points: [
          'Phiên bị thay đổi trên cả hai máy tính sẽ được giữ thành hai bản, không bao giờ bị gộp.',
          'Để bản sao lưu được ưu tiên, đánh dấu **Buộc: bản trong bản sao lưu thay cho …**. **Sao lưu buộc…** trên một tài khoản làm điều ngược lại. Cả hai đều cần ứng dụng máy tính, hoặc một thiết bị được phép làm thao tác nguy hiểm.',
        ],
      },
      {
        heading: 'Hoàn tác một lần kéo về hoặc khôi phục',
        steps: [
          'Ở **Gần đây**, tìm công việc đó: **Xem tất cả** mở các công việc cũ hơn trên **Tài khoản › Thay đổi gần đây**.',
          'Nhấn **Hoàn tác**.',
          'Nhấn **Chạm lần nữa để hoàn tác**.',
        ],
        points: [
          'Bạn có thể hoàn tác trong bảy ngày. Bản thân một lần sao lưu thì không có gì để hoàn tác.',
        ],
        links: [{ label: 'Mở Thay đổi gần đây', path: '/accounts/changes' }],
      },
      {
        heading: 'Kho lưu trữ và bản lưu trữ',
        intro:
          'Ngoài thư mục sao lưu, bạn có thể thêm kho lưu trữ: các thư mục để lưu trữ cuộc trò chuyện và để chứa những bộ cuộc trò chuyện bạn chia sẻ.',
        steps: [
          'Ở **Kho lưu trữ**, nhấn **Thêm kho lưu trữ…**.',
          'Chọn một thư mục ở **Gợi ý:** hoặc nhập một thư mục vào **Thư mục**, thêm **Nhãn** nếu muốn, rồi nhấn **Thêm kho lưu trữ**.',
          'Trên một bộ, nhấn **Chuyển vào đây…** (hoặc **Bộ mới…** trên kho lưu trữ).',
          'Ở **Nội dung**, chọn **Cuộc trò chuyện** và đánh dấu những cuộc cần lấy.',
          'Ở **Cách thức**, chọn **Sao chép** để vẫn giữ chúng ở đây, hoặc **Di chuyển** để lưu trữ chúng.',
          'Nhấn **Kiểm tra việc nó sẽ làm**, rồi nhấn nút ghi rõ thao tác, ví dụ **Lưu trữ 3 cuộc trò chuyện**.',
        ],
        points: [
          '**Đưa về…** trên một bộ sẽ khôi phục các cuộc trò chuyện của bộ đó theo cùng cách.',
          'Khi tài khoản đã có một cuộc trò chuyện nhưng bản trong bộ lại khác (ví dụ bạn đã tiếp tục nó trên máy tính khác), nhấn **Thay bằng bản trong bộ**: bản của tài khoản được giữ để hoàn tác. Cuộc trò chuyện đang mở ở đây không bao giờ bị thay.',
          'Trên ứng dụng máy tính, kéo thả một tài khoản vào một bộ của kho lưu trữ để mở **Chuyển vào đây…** từ tài khoản đó, hoặc kéo thả một bộ vào một tài khoản để mở **Đưa về…** vào tài khoản đó.',
          'Gỡ bỏ một kho lưu trữ vẫn để nguyên các tệp của nó.',
        ],
      },
      {
        heading: 'Cặp thư mục',
        intro:
          'Một cặp nối một thư mục ở đây với thư mục chứa cùng các dự án trên máy tính khác, để phiên được kéo về nằm đúng dự án tương ứng ở đây (và ngược lại).',
        steps: [
          'Ở **Cặp thư mục**, nhập thư mục trên máy tính này vào **Thư mục trên …**.',
          'Chọn **Máy tính khác**.',
          'Điền **Thư mục trên máy đó**.',
          'Nhấn **Thêm cặp**.',
        ],
        tips: [
          'Máy tính khác chỉ hiện ở đây sau khi nó đã sao lưu vào hoặc kéo về từ các bản sao lưu này; **Xem lại** sẽ kiểm tra lại. Báo cáo của một lần kéo về có **Ghép cặp thư mục…** với các ô đã điền sẵn.',
        ],
      },
      {
        heading: 'Tiếp tục cuộc trò chuyện từ máy tính khác',
        intro:
          'Khi bạn tiếp tục một cuộc trò chuyện do máy tính khác bắt đầu mà chưa có cặp nào cho biết thư mục của nó ở đây, Mother Claude sẽ hỏi: **Chọn thư mục của nó trên máy PC này** (hoặc **trên máy Mac này**).',
        steps: [
          'Xem cuộc trò chuyện đã làm việc ở thư mục nào trên máy tính kia.',
          'Chọn một trong các thư mục ở đây trông giống nó (thư mục khả dĩ nhất đã được chọn sẵn), hoặc chọn **Thư mục khác** và nhập đường dẫn đầy đủ.',
          'Giữ dấu chọn ở ô **Ghép nối** để ghi nhớ sự tương ứng, hoặc bỏ dấu chọn nếu chỉ dùng cho cuộc trò chuyện này.',
          'Nhấn **Tiếp tục ở đây**.',
        ],
        points: [
          'Cuộc trò chuyện chạy trong thư mục bạn chọn; nó không bị di chuyển.',
          'Khi đánh dấu **Ghép nối**, hai thư mục được ghép cặp (nếu hai dự án cùng tên thì ghép thư mục cha của chúng), để các cuộc trò chuyện khác của máy tính kia ở đó tiếp tục ở đây mà không cần hỏi.',
          '**Hủy** không làm gì cả. Tin nhắn bạn đang gửi sẽ chưa được gửi, kèm nút **Thử lại**.',
          'Hộp thoại này hiện khi bạn nhấn **Tiếp tục ở đây**, gửi tin nhắn vào một cuộc trò chuyện đã kết thúc hoặc chọn **Tiếp tục trên tài khoản khác…**, và cả khi thư mục không còn trên máy tính này.',
          'Từ điện thoại, bạn chỉ chọn được thư mục mà Claude Code trên máy tính của bạn đã tin cậy.',
        ],
      },
      {
        heading: 'Máy Mac và Windows, từng bước',
        steps: [
          'Trên máy tính thứ nhất: chọn thư mục sao lưu, tạo cụm mật khẩu và nhấn **Sao lưu ngay**.',
          'Trên máy tính thứ hai: chọn cùng thư mục đó, theo đường dẫn mà máy này truy cập được.',
          'Trên máy tính thứ hai: nhấn **Đặt cụm mật khẩu…**, rồi **Dùng cụm của tôi…**, nhập đúng cụm mật khẩu đó và nhấn **Lưu vào Chuỗi khóa**.',
          'Tùy chọn: ở **Cặp thư mục**, ghép cặp thư mục dự án của bạn với thư mục tương ứng trên máy tính kia.',
          'Nhấn **Kéo về…**, rồi **Kéo về N phiên**.',
          'Mở một cuộc trò chuyện và nhấn **Tiếp tục ở đây**. Chọn thư mục của nó nếu được hỏi.',
          'Để mang về máy kia: nhấn **Sao lưu ngay** trên máy tính này, rồi **Kéo về…** trên máy kia.',
        ],
        tips: [
          'Hãy đặt cùng một tên cho mỗi tài khoản trên cả hai máy tính: bản sao lưu được ghép theo tên tài khoản.',
        ],
      },
      {
        heading: 'Từ điện thoại',
        points: [
          'Điện thoại đã ghép nối làm được mọi việc ở đây, trừ đặt hoặc đổi cụm mật khẩu. Điện thoại dùng các nút: kéo thả chỉ có trên ứng dụng máy tính.',
          'Thao tác buộc và quyền tin cậy thư mục cần một thiết bị được phép làm thao tác nguy hiểm (**Điện thoại & thiết bị** trong ứng dụng máy tính).',
        ],
      },
    ],
  },

  // ─────────────────── The browser (Settings and connections), then Teams
  browser: {
    id: 'browser',
    title: 'Tiện ích trình duyệt',
    icon: 'globe',
    group: 'settings',
    summary:
      'Cho phiên đọc và thao tác trong chính Chrome, Edge hoặc Brave của bạn, khi bạn cho phép.',
    intro:
      'Tiện ích Mother Claude cho các phiên Claude Code đọc và thao tác ngay trong trình duyệt của bạn, với các tài khoản bạn đang đăng nhập. Mỗi phiên chỉ làm việc trong nhóm thẻ có màu của riêng nó, mọi trang đều bắt đầu ở chế độ **Tắt**, và các bước rủi ro sẽ chờ bạn trả lời. Các cuộc trò chuyện ChatGPT dùng nó theo cùng quy tắc. Tiện ích chỉ nói chuyện với Mother Claude trên máy tính này; những gì một phiên đọc được gửi cho Claude, hoặc cho ChatGPT trong các cuộc trò chuyện của nó. Tiện ích chỉ có tiếng Anh, nên các nhãn của nó dưới đây được giữ nguyên.',
    keywords: [
      'tiện ích',
      'tiện ích mở rộng',
      'trình duyệt',
      'thẻ',
      'nhóm thẻ',
      'trang web',
      'chế độ trang',
      'bảng bên',
      'ghép nối',
      'tải lên',
      'ẩn danh',
      'cửa sổ ẩn danh',
      'inprivate',
      'cửa sổ',
      'trang công khai',
      'trang web công khai',
    ],
    sections: [
      {
        heading: 'Cài tiện ích',
        steps: [
          'Trên trang **Releases** của dự án, ở mục **Assets**, tải `mother-claude-chrome-<version>.zip` về.',
          'Giải nén vào một thư mục bạn sẽ giữ lâu dài: trình duyệt nạp tiện ích từ đó mỗi lần khởi động.',
          'Mở `chrome://extensions` (`edge://extensions` trong Edge, `brave://extensions` trong Brave).',
          'Bật **Developer mode** (chế độ dành cho nhà phát triển).',
          'Nhấn **Load unpacked** (tải tiện ích đã giải nén) và chọn thư mục vừa giải nén (thư mục chứa `manifest.json`).',
          'Ghim **Mother Claude** từ menu hình mảnh ghép.',
        ],
        points: [
          'Tiện ích chạy trên Chrome, Edge, Brave và Chromium 116 trở lên, không chạy trên Firefox hay Safari. Mỗi trình duyệt ghép nối riêng.',
          'Điện thoại không chạy được tiện ích này.',
        ],
      },
      {
        heading: 'Ghép nối trình duyệt',
        steps: [
          'Trong Mother Claude, mở trang **Trình duyệt**.',
          'Nhấn **Ghép nối trình duyệt**. Một mã sẽ hiện ra; mã chỉ dùng được một lần, trong 5 phút.',
          'Trong trình duyệt, bấm nút Mother Claude: bảng bên mở ra ở **Pair this browser**.',
          'Nhập mã vào **Pairing code** và kiểm tra **Name of this browser**.',
          'Nhấn **Pair**.',
          'Khi bảng bên báo **Connected**, nhấn **Xong** trong Mother Claude.',
        ],
        notes: [
          'Việc ghép nối làm trong ứng dụng máy tính, hoặc trên điện thoại được phép làm thao tác nguy hiểm.',
        ],
        links: [{ label: 'Mở Trình duyệt', path: '/browser' }],
      },
      {
        heading: 'Chọn những gì phiên được làm trên một trang',
        intro: 'Mỗi trang có một chế độ: **Tắt** (mặc định), **Đọc** hoặc **Thao tác**.',
        steps: [
          'Ở **Chế độ trang**, nhấn **Tắt**, **Đọc** hoặc **Thao tác** trên **Mọi trang khác** hoặc trên dòng của một trang.',
          'Để thêm một trang, nhập địa chỉ của nó (ví dụ `https://github.com` hoặc `https://*.example.com`), chọn chế độ rồi nhấn **Thêm**.',
        ],
        points: [
          'Trong bảng bên, **This tab** đặt chế độ cho trang bạn đang mở. **Use the default for this site** xóa chế độ riêng đó.',
          'Mục riêng của một trang được ưu tiên hơn mẫu có ký tự đại diện, và `https://*.example.com` gồm các tên miền con nhưng không gồm chính `example.com`.',
          'Trang nhạy cảm (danh sách có sẵn gồm các trang thanh toán, ngân hàng và đăng nhập) luôn ở **Tắt** cho đến khi bạn đặt chế độ riêng cho trang đó, và luôn hỏi trước khi một phiên mở hoặc thao tác trên trang ấy.',
          'Trên các mạng xã hội như Facebook, Instagram, X, LinkedIn và YouTube, phiên sẽ hỏi bạn trước khi đăng bài, bình luận hoặc gửi bất cứ điều gì. Yêu cầu duyệt hiện nội dung đang viết, và chỉ nội dung đó được gửi đi.',
          '**Thao tác** trên **Mọi trang khác**, trên một mẫu có ký tự đại diện hoặc trên trang nhạy cảm cần ứng dụng máy tính, hoặc một thiết bị được phép làm thao tác nguy hiểm.',
        ],
      },
      {
        heading: 'Cấp công cụ trình duyệt cho phiên',
        points: [
          'Phiên dùng trình duyệt qua các công cụ của Mother Claude, vốn được bật sẵn (**Cài đặt › Công cụ cho Claude Code**).',
          'Phiên bắt đầu bên ngoài Mother Claude cần có thêm plugin Mother Claude (**Phiên bắt đầu ở nơi khác**).',
          'Phiên đã chạy từ trước cần `/reload-plugins` hoặc khởi động lại. Cho đến lúc đó, bảng bên hiện **No browser tools** cho phiên ấy.',
        ],
        links: [{ label: 'Xem Công cụ Claude Code', path: '/help/claude-code-tools' }],
      },
      {
        heading: 'Nhóm thẻ',
        points: [
          'Thao tác trình duyệt đầu tiên của một phiên sẽ mở một nhóm thẻ có màu, đặt tên theo phiên và dự án của nó. Phiên chỉ làm việc trong các thẻ thuộc nhóm của chính nó: mỗi cửa sổ phiên dùng có một nhóm.',
          'Kéo một thẻ vào nhóm để giao nó cho phiên, hoặc kéo ra để lấy lại.',
          '**Sessions in this browser** trong bảng bên cho biết mỗi phiên đang làm gì.',
          'Trong Mother Claude, trang của một phiên có một nhãn mang màu nhóm thẻ và số thẻ của phiên trên mọi trình duyệt. Nhấn vào để xem các thẻ theo từng trình duyệt: tiêu đề và địa chỉ của từng thẻ (không bao giờ kèm chuỗi truy vấn), **cửa sổ ẩn danh** nếu thẻ nằm trong cửa sổ như vậy, thẻ phiên đang dùng được đánh dấu, và nút **Dừng**.',
          'Một phiên vẫn kết nối với nhóm thẻ của nó cho đến khi bạn nhấn **Stop**, đóng nhóm, đóng trình duyệt hoặc thoát Mother Claude — dù bao lâu không có thao tác trình duyệt nào, và cả sau khi phiên kết thúc.',
        ],
      },
      {
        heading: 'Nhiều trình duyệt và cửa sổ ẩn danh',
        points: [
          'Ghép nối tiện ích trong từng trình duyệt bạn dùng, ví dụ Chrome và Edge: khi đó một phiên có thể làm việc trên tất cả cùng lúc, mỗi trình duyệt một nhóm thẻ. Phiên nêu tên trình duyệt khi mở thẻ ở đó.',
          'Thao tác không nêu thẻ nào sẽ chạy trên trình duyệt phiên làm việc gần nhất. Số thẻ của phiên không bao giờ trùng nhau giữa các trình duyệt.',
          'Phiên có thể mở cửa sổ ẩn danh (Incognito trong Chrome, InPrivate trong Edge) khi cần một trình duyệt sạch, chưa đăng nhập. Các thẻ ở đó hiện **cửa sổ ẩn danh**, và các yêu cầu duyệt cũng vậy.',
          'Đóng một cửa sổ, hay cả một trình duyệt, chỉ kết thúc những thẻ ở đó: phiên vẫn giữ các thẻ khác, và đó không phải là Dừng.',
          'Trên trang **Trình duyệt**, mỗi phiên là một dòng liệt kê các trình duyệt của nó, và nút **Dừng** của dòng đó dừng phiên trên tất cả các trình duyệt.',
        ],
      },
      {
        heading: 'Cho tiện ích vào cửa sổ ẩn danh',
        steps: [
          'Mở `chrome://extensions` (`edge://extensions` trong Edge).',
          'Trên **Mother Claude**, nhấn **Details** (chi tiết).',
          'Bật **Allow in Incognito** (trong Edge là **Allow in InPrivate**).',
        ],
        points: [
          'Trình duyệt sẽ khởi động lại tiện ích. Sau đó dòng của trình duyệt này trên trang **Trình duyệt** ghi **được dùng cửa sổ ẩn danh**.',
          'Cho đến lúc đó, phiên nào xin mở cửa sổ ẩn danh sẽ được hướng dẫn cách bật, và không có gì được mở. Cần tiện ích bản 0.1.6 trở lên.',
        ],
      },
      {
        heading: 'Nhiều trang, mạng, cookie và dữ liệu lưu trữ',
        intro:
          'Các phiên có thể làm việc trên nhiều trang cùng lúc và xem những gì bạn thấy trong công cụ dành cho nhà phát triển.',
        points: [
          'Một phiên có thể giữ nhiều thẻ trong nhóm của nó, mỗi thẻ một trang, và làm việc song song trên chúng. Mỗi trang giữ chế độ riêng.',
          '**Mạng**: các yêu cầu một thẻ đã gửi (địa chỉ, trạng thái, kích thước, thời gian), một yêu cầu đầy đủ với header và nội dung, và các tin nhắn WebSocket. Việc ghi lại bắt đầu từ thao tác đầu tiên của phiên trong thẻ: tải lại trang để thấy các yêu cầu của nó từ đầu.',
          '**Cookie**: tên, hạn dùng và các cờ của những cookie được gửi tới trang. Giá trị của chúng, và việc đặt hay xóa một cookie, đều chờ bạn duyệt.',
          '**Cookie cho chương trình khác**: một phiên có thể lưu cookie của một trang vào một tệp riêng tư cho một chương trình trên máy này, chẳng hạn trình tải video. Phiên chỉ nhận đường dẫn của tệp, không bao giờ nhận giá trị. Việc này luôn hỏi bạn trước, và tệp bị xóa sau 10 phút.',
          '**Dữ liệu lưu trữ**: local storage và session storage của trang, và các cơ sở dữ liệu IndexedDB của nó (chỉ đọc). Giá trị, và mọi thay đổi, đều chờ bạn duyệt.',
          'Các header đăng nhập (như `Authorization` và `Cookie`) luôn hiện là `«redacted»`.',
          'Yêu cầu mạng, cookie, ảnh chụp màn hình và console cần quyền **debugger** của tiện ích. Chrome hiện một thanh thông báo khi quyền này đang được dùng.',
        ],
      },
      {
        heading: 'Yêu cầu duyệt',
        points: [
          'Yêu cầu hiện trong Hộp thư, trên trang của phiên, ở **Đang chờ bạn** trên trang **Trình duyệt**, và trong bảng bên. Câu trả lời đầu tiên được tính; không trả lời trong 5 phút được coi là từ chối.',
          'Luôn hỏi khi: vào trang nhạy cảm, điền biểu mẫu có ô mật khẩu, thẻ thanh toán hoặc mã dùng một lần, chạy script, tải tệp lên, đọc hoặc thay đổi giá trị cookie và dữ liệu lưu trữ, đăng bài hoặc gửi trên mạng xã hội, vượt giới hạn mỗi phút, và mọi thao tác trong một phút sau khi bị dừng (Stop).',
          '**Luôn cho phép…** trên một yêu cầu duyệt sẽ lưu một quyền cho phép lâu dài. Các quyền này được liệt kê ở **Luôn cho phép**, nơi **Gỡ bỏ** sẽ rút lại một quyền.',
        ],
      },
      {
        heading: 'Dừng và tiếp tục',
        steps: ['Trong bảng bên, nhấn **Stop** trên phiên đó.'],
        points: [
          'Lệnh đang chạy của phiên sẽ thất bại, các yêu cầu duyệt của nó bị rút lại, và thao tác trình duyệt của nó bị từ chối trong 60 giây, trên mọi trình duyệt phiên đang dùng. Bỏ nhóm thẻ cuối cùng của phiên cũng có tác dụng như vậy; đóng một cửa sổ thì không.',
          'Muốn gỡ sớm hơn, nhấn **Resume** trong bảng bên, hoặc **Tiếp tục** ở **Phiên đang dùng trình duyệt** trên trang **Trình duyệt** (nơi đó cũng có **Dừng**).',
          'Trong một phút đó, các phiên khác thao tác trong các trình duyệt ấy cần được cho phép.',
        ],
      },
      {
        heading: 'Làm việc trên thẻ đang mở',
        intro: 'Đưa một phiên bạn đang có tới trang trước mặt bạn.',
        steps: [
          'Mở trang đó và bấm nút Mother Claude.',
          'Ở **This tab**, nhấn **Read** hoặc **Act**.',
          'Ở **Work here with a session**, chọn phiên (nhấn **Refresh** nếu phiên chưa có trong danh sách).',
          'Viết vào **What should it do here?**.',
          'Nhấn **Connect and send**.',
        ],
        points: [
          'Thẻ sẽ vào nhóm thẻ của phiên ngay trong cửa sổ của thẻ đó, kể cả cửa sổ ẩn danh. Về sau, nhấn **Tell it what to do** trên ô của phiên để gửi thêm.',
          'Phiên nhận lời bạn viết và trang web (chỉ địa chỉ gốc), không bao giờ nhận tiêu đề hay đường dẫn của trang.',
          'Phiên chạy mà không hỏi xin quyền chỉ nhận chỉ dẫn từ ứng dụng máy tính.',
        ],
      },
      {
        heading: 'Trang công khai, không cần trình duyệt của bạn',
        points: [
          'Trang ai cũng đọc được thì không cần trình duyệt đã ghép nối: Chrome, Edge, Brave hoặc Chromium trên máy tính này mở trang đó mà không hiện cửa sổ, trong một hồ sơ trống, không đăng nhập ở đâu cả và bị xóa ngay sau đó. Phiên nhận được nội dung của trang sau khi các script của trang đã chạy, và cả ảnh của trang khi cần xem.',
          'Cách này chỉ để đọc. Với những gì nằm sau bước đăng nhập, hoặc khi cần nhấp và nhập, phiên dùng trình duyệt của bạn như ở trên.',
          'Chỉ mở các địa chỉ công khai, không bao giờ mở thứ gì trên máy tính hay mạng trong nhà của bạn.',
          'Trang chuyển khách sang một trang web khác thì không tự động được đi theo: phiên phải yêu cầu cả địa chỉ đó. Nhờ vậy, những gì bạn cho phép với một trang web chỉ có hiệu lực với trang web đó.',
          'Claude Code hỏi bạn trước, theo chế độ quyền của phiên. **Cho phép và ghi nhớ…** trên thẻ đó cho phép đọc trang web: trang này hoặc mọi trang, cho phiên, dự án của phiên hoặc mọi thứ trên máy tính này. Cuộc trò chuyện ChatGPT cũng hỏi như vậy.',
          '**Hoạt động** liệt kê từng trang đã đọc theo cách này bằng địa chỉ, không bao giờ ghi nội dung của trang.',
        ],
      },
      {
        heading: 'Những việc không bao giờ làm',
        points: [
          'Phiên không bao giờ nhập vào ô mật khẩu, thẻ thanh toán, mã dùng một lần hay các ô bí mật khác: phiên sẽ nhờ bạn tự nhập.',
          'Tệp tải lên chỉ lấy từ thư mục dự án của phiên hoặc thư mục bạn đã thêm ở **Thư mục các phiên được tải tệp lên từ đó**, trong **Tùy chọn** trên trang **Trình duyệt**, không bao giờ từ các thư mục của Claude Code, `~/.ssh` hay những tệp thường chứa bí mật.',
          'Tổng cộng tới 5 MB, tệp được gửi thẳng tới trang. Tệp lớn hơn, như video (mỗi tệp tới 4 GB), do chính Chrome đọc: hãy bật **Allow access to file URLs** cho tiện ích Mother Claude (`chrome://extensions` → Mother Claude → Details).',
          '**Hoạt động** ghi lại công cụ, trang, đường dẫn, kết quả và thời gian, không bao giờ ghi nội dung đã nhập hay đã đọc.',
        ],
      },
      {
        heading: 'Gỡ bỏ trình duyệt, hoặc cập nhật tiện ích',
        points: [
          'Để hủy ghép nối, nhấn **Gỡ bỏ trình duyệt này** (biểu tượng thùng rác) cạnh trình duyệt đó trong danh sách **Trình duyệt**, rồi nhấn **Gỡ bỏ**. Việc này cần ứng dụng máy tính, hoặc một thiết bị được phép làm thao tác nguy hiểm.',
          'Để cập nhật, giải nén bản phát hành mới vào cùng thư mục đó và nhấn mũi tên tải lại trên ô của tiện ích trong `chrome://extensions`. Ghép nối vẫn được giữ.',
        ],
      },
    ],
  },
  teams: {
    id: 'teams',
    title: 'Nhóm phiên',
    icon: 'layers',
    group: 'teams',
    summary:
      'Một trưởng nhóm và các phiên vai trò cùng làm theo bảng tác vụ, trên nhiều thư mục và máy tính, và cách bạn quản lý họ.',
    intro:
      'Một nhóm áp dụng một mẫu cho một dự án và các thư mục khác mà mẫu nêu tên, trên máy tính này hoặc các máy khác của bạn: phiên trưởng nhóm lập kế hoạch cho từng mục tiêu và viết các tác vụ của nó lên bảng của dự án, các phiên vai trò thực hiện chúng, mỗi phiên trong thư mục và trên các tệp của riêng mình, một vai trò khác xem xét kết quả, và chúng nhắn cho nhau trong luồng trao đổi của nhóm. Mother Claude khởi chạy, đánh thức và dừng các phiên do nó chạy, tùy theo công suất cho phép. Bạn thay đổi một nhóm ngay khi nó đang chạy, xem những gì đang chờ bạn, tạm dừng nó, giao tác vụ cho nó theo lịch, và xem những gì đã diễn ra cùng chi phí. **Nhóm** có ba thẻ: các nhóm của bạn, các **Mẫu quy trình** để bắt đầu nhóm, và **Công suất**.',
    keywords: [
      'nhóm',
      'vai trò',
      'trưởng nhóm',
      'bảng tác vụ',
      'tác vụ',
      'mẫu',
      'quy trình',
      'nhánh',
      'luồng công việc',
      'chuyển giao',
      'sơ đồ',
      'thư mục',
      'luồng trao đổi',
      'tin nhắn',
      'tài khoản',
      'dự án mới',
      'mục tiêu',
      'kế hoạch',
      'duyệt',
      'phụ thuộc',
      'đề xuất',
      'phán quyết',
      'loại',
      'bằng chứng',
      'xem xét',
      'kết luận',
      'phát hiện',
      'diff',
      'cổng kiểm tra',
      'gộp',
      'pull request',
      'hoàn tất',
      'danh sách kiểm tra',
      'cần bạn',
      'tạm dừng',
      'tác vụ định kỳ',
      'lịch',
      'hoạt động',
      'chi phí',
      'xuất',
      'nhập',
      'thay đổi nhóm',
      'nhiều nhóm',
      'mô-đun',
      'ứng dụng nhỏ',
      'siêu ứng dụng',
      'bản sao',
    ],
    sections: [
      {
        heading: 'Bắt đầu một nhóm',
        steps: [
          'Mở **Nhóm** và nhấn **Bắt đầu một nhóm** (có trên mọi thẻ của Nhóm).',
          'Chọn **Dự án**. Trên ứng dụng máy tính, bạn cũng có thể nhập bất kỳ thư mục nào của máy này, nhấn **Chọn…** để chọn một thư mục, hoặc tạo thư mục mới bằng **Dự án mới…** (bên dưới).',
          'Chọn một **Mẫu**: các mẫu được xếp theo mục đích sử dụng. Mở **Nhóm này làm việc thế nào** để xem một tác vụ đi qua nhóm từng bước, theo đúng cách bạn thiết lập ở đây.',
          'Nếu mẫu nêu thêm **Thư mục** ngoài dự án, hãy cho biết mỗi thư mục ở đâu: **Máy tính** của nó (máy này hoặc một máy đã ghép đôi) và **Thư mục**. Thư mục **không bắt buộc** có thể để trống.',
          'Nếu có nhiều tài khoản, chọn **Tài khoản**.',
          'Tùy chọn: viết **Yêu cầu cho trưởng nhóm (không bắt buộc)**, hoặc nhấn một ví dụ của mẫu ở **Bắt đầu từ một ví dụ:** để điền sẵn; **Trước khi bắt đầu:** cho biết cần chuẩn bị gì, **Kết quả nhận được:** cho biết nhóm sẽ giao gì. Yêu cầu trở thành mục tiêu đầu tiên trên bảng.',
          'Ở **Mức cẩn thận**, chọn **Cẩn thận như thường lệ**, hoặc **Sớm có bản đầu tiên** cho thứ bạn muốn dùng thử trước (bên dưới).',
          'Ở **Kế hoạch của mỗi mục tiêu**, chọn **Hỏi tôi** để tự duyệt kế hoạch của từng mục tiêu trước khi các tác vụ của nó bắt đầu, hoặc **Cứ tiến hành** để trưởng nhóm tự cho chúng bắt đầu. Mẫu quyết định lựa chọn ban đầu; các mẫu có sẵn đều hỏi bạn.',
          'Ở **Lần xem xét cuối của mỗi mục tiêu**, chọn **Hỏi tôi** để tự đưa ra kết luận cuối cho từng mục tiêu khi các tác vụ của nó đã xong, trước khi trưởng nhóm hoàn tất nó, hoặc **Cứ tiến hành** để nhóm tự quyết. Các mẫu có sẵn đều hỏi bạn.',
          'Ở **Vai trò**, **Mọi vai trò** đặt **Mô hình**, **Mức nỗ lực** và **Chế độ quyền** cho mọi vai trò do Claude chạy cùng một lúc; bên dưới vẫn có thể đổi từng vai trò. Dòng dưới mỗi tên cho biết vai trò đó thực sự chạy bằng gì, và vì sao. Đổi **Mô hình** (chọn trong những gì Claude Code hoặc ChatGPT cung cấp cho bạn), **Mức nỗ lực**, **Chế độ quyền**, **Máy tính** hoặc **Bắt đầu cùng nhóm** của nó nếu muốn: điều bạn chọn có hiệu lực trong nhóm này. Nếu có nhiều tài khoản, **Nâng cao** cho một vai trò dùng tài khoản riêng.',
          'Để đổi bất cứ điều gì khác của mẫu chỉ cho nhóm này, nhấn **Thay đổi thêm cho nhóm này…** (bên dưới).',
          'Nếu mẫu có sẵn **Tác vụ định kỳ**, hãy đánh dấu những cái nhóm sẽ tạo trên bảng vào đúng giờ của chúng; ban đầu không cái nào được đánh dấu.',
          'Nhấn **Bắt đầu nhóm**.',
        ],
        points: [
          'Các mẫu có sẵn. **Phần mềm**: Software delivery (phát triển phần mềm), Spec-driven delivery (phát triển theo đặc tả), End-to-end delivery (từ đặc tả đến khi gộp), Bug fixing (sửa lỗi), Several projects (nhiều dự án), Across your computers (trên các máy tính của bạn), Mac and Windows delivery (ứng dụng cho Mac và Windows), Several teams, one application (nhiều nhóm, một ứng dụng), Module team (nhóm làm một phần), Maintenance crew (nhóm bảo trì), Migration & modernisation (chuyển đổi và hiện đại hóa) và Security review & hardening (rà soát và củng cố bảo mật). **Sản phẩm, ứng dụng & trò chơi**: Product discovery & delivery (tìm hiểu rồi xây dựng sản phẩm), Game studio (xưởng trò chơi), Mobile app (ứng dụng di động) và Website (trang web). **Tiếp thị & truyền thông**: Campaign studio (xưởng chiến dịch), Marketing campaign (chiến dịch tiếp thị) và Content production (sản xuất nội dung). **Viết & nội dung**: Documentation (tài liệu), Long-form writing (viết dài), Translation & localization (dịch và bản địa hóa) và Course & training material (khóa học và tài liệu đào tạo). **Nghiên cứu & dữ liệu**: Research & analysis (nghiên cứu và phân tích) và Data analysis & report (phân tích dữ liệu và báo cáo). **Kinh doanh & vận hành**: Browser operations (thao tác trình duyệt), Support knowledge base (kho kiến thức hỗ trợ), Proposal & RFP response (đề xuất và hồ sơ dự thầu), Policy & contract review (rà soát chính sách và hợp đồng), Hiring kit (bộ tài liệu tuyển dụng) và Event planning (lên kế hoạch sự kiện).',
          'Một số nhóm đảm nhận trọn một công việc: **Campaign studio** đi từ nghiên cứu đến bài viết, hình ảnh và phim cho từng trang mà chiến dịch chạy; **Game studio** và **Product discovery & delivery** tìm hiểu trước, rồi hỏi bạn có nên làm hay không. Mỗi bước là một mục tiêu riêng, với kế hoạch do bạn duyệt.',
          'Ngoài **Phần mềm** và **Sản phẩm, ứng dụng & trò chơi**, một mẫu làm việc trong bất kỳ thư mục nào: hãy tạo một thư mục bằng **Dự án mới…** cho kế hoạch và công việc. Các vai trò chỉ làm trên tệp của mình, và vai trò kiểm tra công việc không thay đổi gì.',
          'Khi mẫu để Mother Claude chạy cổng kiểm tra, **Bắt đầu nhóm** trước hết hiện lệnh của nó, lệnh này sẽ chạy mà không hỏi ai trên mã mà một vai trò vừa viết: chỉ nhấn **Cho chạy lệnh và bắt đầu nhóm** nếu bạn tin lệnh đó. Việc này cần ứng dụng máy tính hoặc một thiết bị bạn đã cho phép thao tác nguy hiểm, và **Tiếp tục** cũng hỏi như vậy.',
          'Mỗi thư mục chỉ thuộc một nhóm tại một thời điểm. Vai trò có worktree riêng cần thư mục của nó là một kho git.',
          'Thư mục của máy tính khác được gợi ý từ các dự án mà máy đó biết. Nhập thư mục, **Chọn…** và **Dự án mới…** chỉ có trên ứng dụng máy tính; điện thoại chỉ gợi ý các dự án đã biết.',
        ],
        tips: [
          'Các nhóm tác tử của chính Claude Code, trong các phiên tương tác của bạn, không phải nhóm của Mother Claude: những gì chúng báo nằm ở **Phiên › Tác tử › Đồng đội**.',
        ],
        links: [{ label: 'Mở Nhóm', path: '/teams' }],
      },
      {
        heading: 'Thay đổi mẫu cho riêng một nhóm',
        intro:
          'Một mẫu giữ các thiết lập thường dùng của bạn. Mỗi nhóm bạn bắt đầu từ mẫu có thể có thiết lập khác, và mẫu vẫn giữ nguyên.',
        steps: [
          'Trong **Bắt đầu một nhóm**, nhấn **Thay đổi thêm cho nhóm này…**. Mẫu mở ra dưới dạng sơ đồ, như nhóm này sẽ có.',
          'Chọn một vai trò để đổi chỉ dẫn, các tệp, ngân sách, loại tác vụ và những thứ khác của nó, thêm và xóa vai trò, hoặc lấy vai trò từ một mẫu khác (**Thêm từ một mẫu…**). Chọn **Xem xét**, **Gộp** hoặc không chọn gì để đổi các bước xem xét, các lệnh kiểm tra và thiết lập của nhóm.',
          'Nhấn **Dùng cho nhóm này**. Bảng bắt đầu ghi **Đã thay đổi cho nhóm này**; **Hoàn tác thay đổi** đưa về như mẫu.',
          'Nhấn **Bắt đầu nhóm**.',
        ],
        points: [
          '**Mô hình** hoặc **Mức nỗ lực** bạn chọn cho một vai trò có hiệu lực với mọi tác vụ của vai trò đó trong nhóm này, kể cả trưởng nhóm.',
          'Khi bạn không chọn gì, ô đó ghi **Theo quy tắc**: các quy tắc ở **Nhóm › Công suất › Mô hình** chọn theo loại của từng tác vụ. Mô hình và mức nỗ lực mà mẫu nêu chỉ được dùng khi các quy tắc đó không nói gì.',
          'Khi nhóm đang chạy, **Thay đổi nhóm** đổi được cùng những thiết lập đó (bên dưới).',
        ],
      },
      {
        heading: 'Sớm có bản đầu tiên, hay cẩn thận',
        intro:
          'Một nhóm đọc từng tác vụ đã xong trước khi tác vụ sau dựa vào nó. Cách này tìm ra lỗi sớm, nhưng mất thời gian: phần lớn một mục tiêu lớn là tác vụ này chờ tác vụ kia.',
        points: [
          '**Sớm có bản đầu tiên** bỏ bước đó: trưởng nhóm lên kế hoạch cho phiên bản nhỏ nhất chạy được từ đầu đến cuối, một tác vụ xong là được tính ngay, và toàn bộ được xem xét một lần, ở cuối. Mọi vai trò làm việc ở mức nỗ lực cao là tối đa, trừ khi bạn chọn cao hơn cho một vai trò, và lỗi nhỏ được nêu ra thay vì sửa. Các lệnh kiểm tra do Mother Claude chạy vẫn như thường.',
          'Chọn nó khi bắt đầu nhóm, hoặc nhấn **Hướng tới sớm có bản đầu tiên** trên trang của một nhóm đang chạy: các vai trò của nhóm biết ngay. **Trở lại cẩn thận như thường lệ** đưa các bước xem xét trở lại cho mọi tác vụ xong từ lúc đó. Lựa chọn này không được nhớ cho nhóm sau của mẫu.',
          'Điều làm một nhóm chậm thường không phải là số vai trò: đó là mức nỗ lực **max** (**Nhóm › Công suất › Mô hình**), nhiều tác vụ nối tiếp nhau cho một vai trò, và một người xem xét đọc mọi thứ ở mức đó. Trang của mục tiêu cho biết đó là gì, ở **Thời gian đã đi vào đâu**.',
          'Một việc vài giờ thường được một phiên làm xong sớm hơn. Một nhóm có lợi khi nhiều phần có thể làm song song, hoặc khi công việc phải được kiểm tra bởi ai đó không viết ra nó.',
        ],
      },
      {
        heading: 'Bắt đầu trên một dự án mới',
        steps: [
          'Trong **Bắt đầu một nhóm**, nhấn **Dự án mới…**.',
          'Ở **Trong thư mục**, cho biết thư mục sẽ chứa nó (hoặc nhấn **Chọn…**), rồi điền **Tên**.',
          'Nhấn **Tạo thư mục**. Mother Claude tạo thư mục đó, một kho git với một commit đầu tiên trống, và lấy nó làm dự án.',
          'Chọn các mục còn lại và nhấn **Bắt đầu nhóm**.',
        ],
        points: [
          'Tên là tên của một thư mục mà cả Mac lẫn Windows đều giữ nguyên. Thư mục không bao giờ được tạo bên trong thư mục cấu hình của Claude Code hay thư mục dữ liệu của Mother Claude.',
        ],
      },
      {
        heading: 'Những gì cần bạn',
        intro:
          'Những gì các nhóm đang chạy của bạn chờ ở bạn nằm trong một danh sách, **Cần bạn**: đứng đầu thẻ **Nhóm** (của mọi nhóm, mỗi mục kèm nhóm của nó) và trên trang của một nhóm (của riêng nhóm đó, phía trên các vai trò). Mục **Nhóm** trên menu và thẻ **Nhóm** trên điện thoại cho biết có bao nhiêu.',
        points: [
          'Mỗi dòng cho biết đó là gì, đã chờ bao lâu và nói về điều gì, kèm một nút: **Kế hoạch chờ duyệt** (**Đọc kế hoạch**), **Xem xét** (**Xem xét công việc**), **Xem xét cuối** (**Xem xét thay đổi**), **Vai trò được đề nghị** (**Chấp thuận hoặc từ chối**), **Nhóm được đề nghị** (**Bắt đầu hoặc từ chối**), **Chờ một nhóm** (**Mở nhóm đó**), **Câu hỏi** (**Trả lời**), **Vai trò đang chờ** và **Ngân sách** (**Công suất**), **Vai trò không khởi động được** (**Khởi động lại**), **Bị đình trệ** (**Xem vai trò**), **Việc ở nơi khác** (**Xong**), **Chờ một máy tính** (**Xem các lệnh kiểm tra**) và **Cổng kiểm tra** (**Xác nhận lệnh**, hoặc **Giao cổng kiểm tra cho trưởng nhóm**).',
          'Trên trang của một nhóm, nút trả lời ngay tại đó; trên thẻ **Nhóm**, nút mở trang của nhóm tại mục tiêu, tác vụ hoặc đề nghị đó. Thẻ của mỗi nhóm cho biết có bao nhiêu mục là của nó, chẳng hạn **2 cần bạn**.',
          'Điện thoại của bạn nhận một thông báo khi từng mục bắt đầu, và một lời nhắc nếu nó vẫn còn chờ sau khoảng thời gian bạn chọn ở **Những gì vẫn cần bạn** trong **Nhóm › Công suất › Cài đặt** (một giờ, trừ khi bạn đổi).',
          'Danh sách được tính từ bảng tác vụ và nhóm mỗi lần được đọc: nó vẫn còn sau khi khởi động lại và giống nhau trên mọi thiết bị. Một nhóm đã dừng không cần gì.',
          'Claude Code vẫn hỏi về một số lệnh ngay cả khi một vai trò chạy không hỏi quyền, ví dụ xóa một thư mục được ghi bằng biến. Khi không ai trả lời trong 10 phút, vai trò nhận câu trả lời không và làm theo cách khác, để cả nhóm không phải chờ suốt đêm. Đổi thời gian này ở **Câu hỏi không ai trả lời** trong **Nhóm › Công suất › Cài đặt**, hoặc nhấn **Không bao giờ hỏi tôi…** trên trang của nhóm để các vai trò như vậy nhận ngay câu trả lời có (xem **Quyền**).',
        ],
      },
      {
        heading: 'Một nhóm trên nhiều thư mục',
        intro:
          'Một mẫu có thể nêu thêm các thư mục ngoài dự án, chẳng hạn một ứng dụng, API của nó và tài liệu của nó, mỗi phần một thư mục riêng, có thể nằm trên máy tính khác.',
        points: [
          'Mỗi vai trò làm việc trong một thư mục trong số đó, hoặc trong dự án nếu nó không nêu thư mục nào: phiên, worktree và các tệp nó được sửa đều thuộc thư mục đó. Nó cũng có thể được dùng thêm các thư mục khác.',
          'Khi bắt đầu nhóm, bạn cho biết mỗi thư mục ở đâu. Vai trò có thư mục không bắt buộc mà bạn bỏ trống sẽ không bao giờ khởi chạy và không nhận tác vụ nào; ô của nó cho biết lý do.',
          'Trang của nhóm liệt kê các thư mục ở mục **Thư mục**, và ô của mỗi vai trò cho biết thư mục nó làm việc.',
        ],
      },
      {
        heading: 'Bảng tác vụ',
        points: [
          'Tác vụ đi qua các cột **Cần làm**, **Đã nhận**, **Đang làm**, **Xem xét**, **Xong**, **Thất bại** và **Đã hủy**. Trên điện thoại, ô chọn **Trạng thái** hiện từng cột một.',
          'Khi bảng đã có mục tiêu, mỗi mục tiêu có một làn riêng: trạng thái, số tác vụ đã xong, và các tác vụ của nó. Mục tiêu đã kết thúc được thu gọn sẵn; nút trước tiêu đề của nó để thu gọn hoặc mở ra. **Tác vụ không thuộc mục tiêu nào** nằm cuối cùng.',
          'Trưởng nhóm viết các tác vụ, còn các phiên vai trò báo cáo về tác vụ của mình. Bạn cũng có thể thêm mục tiêu và tác vụ.',
          'Ô của mỗi tác vụ cho biết điều gì đang giữ nó lại: **chờ kế hoạch**, **chờ #3** (một tác vụ mà nó dựa trên), **chờ gộp #3** (tác vụ đó đã xong nhưng kết quả chưa được gộp), **chờ mục tiêu #2** (một mục tiêu mà mục tiêu của nó làm sau), **không bắt đầu được** (một tác vụ mà nó dựa trên đã kết thúc mà chưa xong, hoặc một mục tiêu mà mục tiêu của nó làm sau đã bị hủy), **được đề xuất**, **cần một quyết định** (hoặc **cần bạn**), **xem lại lúc 14:30** (vai trò của nó đã tạm gác đến lúc đó, vì một việc bên ngoài), **chờ bạn ở nơi khác**, **bị chặn**, và khi đã xong thì **chờ gộp**, cùng **còn băn khoăn** nếu nó còn điều băn khoăn.',
          'Làn của một mục tiêu ghi **sau mục tiêu #2** khi các tác vụ của nó đang chờ mục tiêu đó, và **một câu hỏi cho bạn** khi trưởng nhóm hỏi bạn về nó.',
          'Tác vụ ở cột **Xem xét** cho biết việc xem xét nó đang ở đâu: **bước 2**, **cần bạn xem xét**, **cần phán quyết** hoặc **đang kiểm tra**. Tác vụ bị một lần xem xét trả lại ghi **bị trả lại**, còn tác vụ trượt cổng kiểm tra ghi **kiểm tra trượt**. Tác vụ xem xét nằm dưới tác vụ mà nó xem xét (**việc xem xét**), lần xem xét cuối của một mục tiêu nằm ở đầu làn của mục tiêu đó, và cả hai đều không được tính vào số tác vụ của bảng.',
        ],
      },
      {
        heading: 'Mục tiêu và kế hoạch của chúng',
        intro:
          'Mục tiêu là điều nhóm hướng tới, và thế nào là xong. Yêu cầu bạn viết khi bắt đầu nhóm là mục tiêu đầu tiên của nhóm; mọi tác vụ đều có thể thuộc về một mục tiêu.',
        steps: [
          'Để thêm mục tiêu, nhấn **Mục tiêu mới**, điền **Tiêu đề** và **Mô tả**, tùy chọn đánh dấu ở **Làm sau** các mục tiêu mà nó dựa trên, rồi nhấn **Thêm mục tiêu**.',
          'Trưởng nhóm lập kế hoạch cho nó: viết kế hoạch, vào một tệp của dự án nếu được phép (**Tệp kế hoạch**), và viết các tác vụ của mục tiêu. Các tác vụ đó chờ đến khi kế hoạch được duyệt.',
          'Khi nhóm hỏi bạn, mục tiêu hiện **Chờ bạn duyệt** và điện thoại của bạn nhận một thông báo (**Kế hoạch**). Chạm vào tiêu đề của mục tiêu để mở nó.',
          'Đọc kế hoạch và các tác vụ của nó, rồi nhấn **Duyệt kế hoạch**: các tác vụ bắt đầu khi công suất cho phép. Hoặc viết vào **Cần đổi gì (để trả lại)** và nhấn **Trả lại**: trưởng nhóm sửa kế hoạch rồi hỏi lại.',
        ],
        points: [
          'Với **Cứ tiến hành**, trưởng nhóm tự cho mỗi mục tiêu bắt đầu khi đã viết xong các tác vụ của nó. Bạn có thể duyệt một kế hoạch trước khi có ai hỏi.',
          'Trang của mục tiêu còn liệt kê các tác vụ của nó cùng số tác vụ đã xong, báo cáo mà trưởng nhóm viết khi đóng mục tiêu, và các phán quyết đã đưa ra về nó.',
          '**Hủy mục tiêu** cũng hủy các tác vụ chưa kết thúc của nó.',
          'Nếu kế hoạch thay đổi trong lúc bạn đang đọc, trang của nó sẽ báo, và **Duyệt kế hoạch** chờ đến khi bạn đọc lại và nhấn **Tôi đã đọc lại**.',
          'Trong lúc lập kế hoạch, trưởng nhóm có thể hỏi bạn những điều chỉ bạn quyết định được về mục tiêu. Trang của mục tiêu sẽ báo, và ở **Trưởng nhóm hỏi bạn**, mỗi câu hỏi cho biết câu trả lời ảnh hưởng đến điều gì, các lựa chọn của nó (lựa chọn trưởng nhóm **khuyên dùng** được đánh dấu) và một ô để bạn viết bằng lời của mình khi câu hỏi nhận điều đó. Chọn, viết, rồi nhấn **Trả lời**, ở đây hoặc trên điện thoại (**Câu hỏi**). Các câu trả lời của bạn được giữ ở **Những gì đã thống nhất**.',
          'Trưởng nhóm xin duyệt kế hoạch khi các câu hỏi về nó đã được trả lời. Bạn có thể duyệt trước đó.',
          'Một mục tiêu có thể làm sau các mục tiêu khác: kế hoạch của nó có thể được duyệt ngay, còn các tác vụ của nó bắt đầu khi từng mục tiêu đó đã xong. Trang của nó liệt kê các mục tiêu đó ở **Làm sau**; muốn thay đổi, mở **Đổi các mục tiêu cần xong trước**, đánh dấu các mục tiêu rồi nhấn **Lưu thứ tự**.',
        ],
      },
      {
        heading: 'Thêm tác vụ',
        steps: [
          'Trong nhóm, nhấn **Tác vụ mới**.',
          'Điền **Tiêu đề** và **Việc cần làm**: làm gì, vì sao, và thế nào là xong.',
          'Tùy chọn: ở **Cho mục tiêu**, chọn mục tiêu mà tác vụ phục vụ, và ở **Dựa trên (số của các tác vụ)**, các tác vụ mà nó dựa trên, ví dụ `3, 4`: tác vụ bắt đầu khi từng tác vụ đó đã xong (được chấp nhận) và trưởng nhóm đã gộp kết quả của nó.',
          'Tùy chọn: viết **Tiêu chí nghiệm thu (mỗi dòng một tiêu chí)**.',
          'Chọn **Vai trò** và **Ưu tiên**. Khi các vai trò cùng một loại, một lựa chọn như **Bất kỳ implementer nào** giao tác vụ cho vai trò rảnh đầu tiên trong số đó. Khi có nhóm khác làm việc cho nhóm này, danh sách có cả các nhóm đó.',
          'Tùy chọn: chọn **Loại** và điền **Tệp (mỗi dòng một tệp)** và **Ràng buộc (mỗi dòng một ràng buộc)**.',
          'Tùy chọn: ở **Sản phẩm bàn giao (mỗi dòng một tệp)**, ghi các tệp mà tác vụ phải để lại trong thư mục của vai trò, ví dụ `docs/report.md`. Mother Claude kiểm tra từng tệp khi tác vụ hoàn thành.',
          'Nhấn **Thêm tác vụ**.',
        ],
      },
      {
        heading: 'Tác vụ theo lịch: tác vụ định kỳ',
        intro:
          'Một tác vụ định kỳ đặt một tác vụ lên bảng vào những lúc bạn chọn, chẳng hạn mỗi thứ Hai lúc 09:00, "Cập nhật các thư viện phụ thuộc". Nó không dùng mô hình và không tốn token cho đến khi tác vụ của nó được giao.',
        steps: [
          'Trên trang của nhóm, ở **Tác vụ định kỳ**, nhấn **Tác vụ định kỳ mới**.',
          'Điền tác vụ như với **Tác vụ mới**: **Tiêu đề**, **Việc cần làm**, **Giao cho** (một vai trò, bất kỳ vai trò nào của một loại, hoặc **Trưởng nhóm sẽ giao**), **Ưu tiên** và các mục còn lại.',
          'Ở **Khi nào**, chọn **Một lần**, **Hằng ngày**, **Hằng tuần** (kèm các ngày) hoặc **Cron**, như với một lời nhắn hẹn giờ, rồi kiểm tra các lần tiếp theo hiện ra.',
          'Tùy chọn: đánh dấu **Bỏ qua khi tác vụ nó tạo lần trước vẫn chưa xong**.',
          'Nhấn **Thêm tác vụ định kỳ**.',
        ],
        points: [
          'Tác vụ của nó là của Mother Claude, chờ và được xem xét như mọi tác vụ, và trưởng nhóm được báo. Một tác vụ định kỳ không bao giờ nêu mục tiêu hay các tác vụ mà nó dựa trên.',
          '**Tác vụ định kỳ** liệt kê từng cái với tác vụ nó tạo và cho ai, lần tới, và lần chạy trước ra sao (**Đã tạo tác vụ 12**, **Đã bỏ qua**, **Bị lỡ**, **Chưa tạo được**), kèm **Tạo tác vụ ngay**, **Tắt** hoặc **Bật**, **Thay đổi** và **Gỡ bỏ**.',
          'Một nhóm đã dừng hoặc đang tạm dừng không tạo gì. Một lần đến hạn bị lỡ khi không có gì chạy sẽ được tạo trong vòng 15 phút (tác vụ định kỳ một lần thì trong vòng một ngày); muộn hơn thì được đánh dấu **Bị lỡ**.',
          'Mỗi nhóm giữ tối đa 20 tác vụ định kỳ. Khi một vai trò của nhóm chạy không cần hỏi quyền, việc thêm, thay đổi và tạo tác vụ ngay cần ứng dụng máy tính hoặc một thiết bị được phép thao tác nguy hiểm.',
          '**Lịch sử**, khi một tác vụ định kỳ đã chạy, liệt kê 20 lần chạy gần nhất, mới nhất trước: mỗi lần ra sao, tác vụ mà một lần đã tạo đặt lên bảng và chi phí của tác vụ đó, kèm tổng cộng.',
          'Một mẫu có thể kèm tối đa năm tác vụ định kỳ: **Bắt đầu một nhóm** đưa chúng ra ở **Tác vụ định kỳ**, không cái nào được đánh dấu sẵn, và **Nhập…** hiện tác vụ mà mỗi cái sẽ tạo, từng chữ.',
        ],
      },
      {
        heading: 'Xử lý một tác vụ',
        intro: 'Chạm vào một tác vụ để mở nó.',
        points: [
          'Trang của tác vụ cho biết mục tiêu mà nó phục vụ, các tác vụ mà nó dựa trên và tiến độ của từng tác vụ đó, và điều nó đang chờ.',
          'Đổi **Ưu tiên**, **Vai trò** hoặc **Dựa trên (số của các tác vụ)** của tác vụ khi nó chưa kết thúc.',
          'Nhập **Ghi chú cho phiên** và nhấn **Thêm ghi chú**.',
          'Nhấn **Bỏ chặn** trên tác vụ bị chặn, hoặc **Trả lời** khi phiên giữ nó cần điều gì đó (bên dưới). Tác vụ đang chờ kế hoạch của mục tiêu hoặc chờ các tác vụ mà nó dựa trên sẽ tự bắt đầu, khi kế hoạch được duyệt và các tác vụ đó đã xong và được gộp.',
          'Ở cột Xem xét, nhấn **Chấp nhận** hoặc **Trả lại**. Muốn nâng cấp tác vụ, hãy đánh dấu **Khi trả lại: dùng mô hình mạnh hơn hoặc nỗ lực cao hơn** trước; lựa chọn này không có với vai trò mà bạn đã chọn mô hình và mức nỗ lực. Khi có các bước xem xét, **Chấp nhận luôn** kết thúc việc xem xét ở mọi bước, còn ở bước của bạn hoặc của trưởng nhóm, bạn đưa ra kết luận thay vào đó (bên dưới).',
          'Ở **Kết quả**, tác vụ đã xong hiện **Điều còn băn khoăn** và **Bằng chứng, theo báo cáo của vai trò** của phiên giữ nó: từng lệnh nó đã chạy, kèm mã thoát và những gì lệnh in ra. Mother Claude không chạy lệnh nào trong số đó. Cổng kiểm tra mà Mother Claude tự chạy nằm riêng, ở **Bằng chứng, do Mother Claude chạy**.',
          'Ở **Tiêu chí nghiệm thu**, mỗi tiêu chí hiện câu trả lời mà vai trò đưa ra khi làm xong: **Đạt**, **Thất bại**, **Bị chặn** hoặc **Chưa chạy**, kèm điều đã cho thấy nó. Cũng như bằng chứng, các câu trả lời là lời khẳng định của vai trò.',
          '**Những gì nó đã thay đổi, do Mother Claude đọc** cho biết các tệp và số dòng mà kết quả của nó đã thay đổi, theo những gì Mother Claude tự đọc khi nó làm xong, và nêu tên các tệp mà tác vụ không nhắc tới.',
          'Ở **Sản phẩm bàn giao**, tác vụ liệt kê các tệp nó phải để lại và, khi đã xong, những gì Mother Claude tìm thấy ở mỗi tệp: **Đã bàn giao**, **Thiếu**, **Trống**, **Không đổi**, **Không phải tệp** hoặc **Chưa kiểm tra**. Vai trò không thể báo tác vụ là xong khi còn một tệp bị thiếu, trống hoặc không đổi. Nhấn **Đọc** để đọc một tệp đã được bàn giao, ở đây hoặc trên điện thoại: một tài liệu Markdown, văn bản thường hoặc một hình ảnh, kèm việc nó có thay đổi từ đó hay không.',
          'Trang của một mục tiêu gom tất cả vào một chỗ, ở **Kết quả**. **Sao chép văn bản** hoặc **Sao chép ảnh** đưa kết quả vào bộ nhớ tạm, **Lưu thành…** lưu nó thành tệp, và trên máy tính, **Hiện trong Finder** (hoặc File Explorer) chọn tệp đó trong thư mục của nó.',
          '**Hủy tác vụ** để dừng nó; **Mở lại** đưa tác vụ đã kết thúc trở lại.',
          'Ở **Tin nhắn**, trang của tác vụ hiện những gì nhóm đã viết về nó.',
        ],
      },
      {
        heading: 'Mã nguồn xuất phát của tác vụ, và việc gộp',
        intro:
          'Một vai trò có worktree riêng bắt đầu mỗi tác vụ từ mã nguồn mới nhất của nhóm, và những gì dựa trên một tác vụ đã xong phải chờ trưởng nhóm gộp kết quả của tác vụ đó.',
        points: [
          'Mỗi tác vụ mở đầu bằng các lệnh git đưa worktree của vai trò về mã nguồn đó. Vai trò chạy các lệnh này trước tiên, và đúng các lệnh đó không cần xin quyền. Trang của tác vụ cho thấy commit và các lệnh ở **Mã nguồn xuất phát**.',
          'Không có gì của vai trò bị mất: kết quả đã xong mà chưa được gộp vẫn nằm dưới mã nguồn mới, còn kết quả bị từ chối được giữ trên một nhánh, `mother-claude/kept/<role>-<task>`.',
          'Trên máy tính khác, Mother Claude gửi mã nguồn và tự đặt worktree của vai trò ở đó, trước mỗi tác vụ. Trong lúc ấy ô của vai trò cho biết: **Mã nguồn cho tác vụ #4 đang được gửi đến DESKTOP-PC**.',
          'Một tác vụ đã xong mà trưởng nhóm chưa gộp kết quả hiện **chờ gộp**. Cho đến khi được gộp, các tác vụ dựa trên nó phải chờ, và các lệnh kiểm tra trên toàn bộ thay đổi của mục tiêu, bước xem xét cuối cùng việc đóng mục tiêu cũng vậy.',
          'Mother Claude tự nhận ra lần gộp. Nó không nhận ra được squash hay rebase: khi đó trưởng nhóm cho biết, hoặc bạn nhấn **Đã được gộp** trên trang của tác vụ, cả với kết quả không ai cần gộp.',
        ],
      },
      {
        heading: 'Khi một vai trò đề xuất tác vụ hoặc cần bạn',
        points: [
          'Vai trò tìm thấy thêm việc ngoài tác vụ của mình sẽ đề xuất việc đó trên bảng thay vì tự làm thêm. Ô của tác vụ ghi **được đề xuất**; trang của nó cho biết ai đề xuất và từ tác vụ nào.',
          'Mở một đề xuất và nhấn **Chấp nhận đề xuất** (có thể sửa trước nếu muốn), hoặc **Từ chối**, kèm ghi chú lý do nếu muốn. Trưởng nhóm cũng có thể trả lời đề xuất.',
          'Vai trò không thể làm tiếp sẽ nói nó cần gì: thêm ngữ cảnh, một quyết định, hoặc quyền truy cập. Trưởng nhóm trả lời, hoặc chuyển câu hỏi cho bạn; nhu cầu về quyền truy cập đến với bạn ngay.',
          'Câu hỏi dành cho bạn hiện **cần bạn** trên ô của tác vụ và một thông báo ở đây, và điện thoại của bạn nhận một thông báo (**Câu hỏi**). Mở tác vụ, viết **Câu trả lời của bạn** và nhấn **Trả lời**: vai trò làm tiếp, và trưởng nhóm biết bạn đã trả lời gì.',
        ],
      },
      {
        heading: 'Phán quyết',
        intro:
          'Trưởng nhóm tự quyết định thay vì để công việc đình trệ, và ghi lại mỗi phán quyết: đã quyết định gì, vì sao, và cái giá nếu sai.',
        points: [
          'Trang của một mục tiêu liệt kê ở **Phán quyết** những phán quyết về mục tiêu đó và các tác vụ của nó.',
          'Để tự ghi một phán quyết, mở mục tiêu rồi mở **Ghi lại một phán quyết**: điền **Đã quyết định**, **Vì sao** và **Cái giá nếu sai**, rồi nhấn **Ghi lại phán quyết**.',
        ],
      },
      {
        heading: 'Xem xét',
        intro:
          'Một mẫu có thể nêu các bước xem xét: ai lần lượt đọc kết quả của một tác vụ đã xong trước khi nó được chấp nhận — một vai trò, bất kỳ vai trò nào của một loại, trưởng nhóm, hoặc bạn. Mother Claude buộc mọi tác vụ đi qua các bước đó, và vai trò đã làm việc không bao giờ tự xem xét nó.',
        points: [
          'Tác vụ đã xong chuyển sang **Xem xét**, ở bước đầu tiên. Ở bước của một vai trò, Mother Claude mở một tác vụ xem xét cho vai trò đó, nằm dưới tác vụ trên bảng (**việc xem xét**): vai trò đọc thay đổi rồi duyệt, hoặc yêu cầu thay đổi kèm những gì nó phát hiện.',
          'Được duyệt ở bước cuối, tác vụ xong. Yêu cầu thay đổi trả tác vụ về vai trò của nó kèm các phát hiện; khi xong lại, nó quay về đúng bước đã trả nó lại.',
          'Một bước có **Chỉ khi các tệp này thay đổi** chỉ nhận tác vụ mà thay đổi của nó chạm tới một trong các tệp đó, chẳng hạn `server/auth/`, và để các tác vụ khác đi tiếp sang bước sau; tác vụ mà Mother Claude không đọc được thay đổi thì vẫn đi qua bước đó, cho chắc chắn. Lần xem xét cuối của một mục tiêu đi qua mọi bước.',
          'Một bước được đánh dấu **Chỉ bước xem xét cuối của một mục tiêu** không nhận tác vụ nào: chẳng hạn, người kiểm thử trên Windows thử mục tiêu đã xong một lần thay vì thử từng tác vụ. Chọn các loại công việc ở **Dành cho mục tiêu nào**, và bước này bỏ qua mục tiêu không có loại nào trong số đó: sau khi chỉ nghiên cứu thì chưa có gì để thử.',
          'Sau số vòng của mẫu (ba vòng nếu mẫu không nói khác), một phiên mới của vai trò tiếp nhận tác vụ, với mô hình mạnh hơn trừ khi bạn đã chọn mô hình cho vai trò đó, thêm hai vòng nữa. Nếu vẫn bị trả lại sau đó, tác vụ chờ phán quyết của trưởng nhóm.',
          'Trang của tác vụ cho biết nó đang ở bước và vòng nào, ai xem xét nó ở đó, và liệt kê **Các kết luận** cùng các phát hiện của chúng.',
          'Ở **Những gì nó đã thay đổi**, nhấn **Xem những gì nó đã thay đổi** để thấy các tệp mà tác vụ đã thay đổi, số dòng thêm và bớt và các commit của nó, rồi nhấn vào một tệp để đọc thay đổi. Khi đã có kết luận, **Từ kết luận gần nhất** chỉ hiện những gì thay đổi sau đó.',
          'Khi không có bước nào, trưởng nhóm xem xét từng tác vụ đã xong như trước, trừ khi mẫu nói nhóm không xem xét gì.',
          'Trong lúc đó, một vai trò có worktree riêng không đứng yên: nó làm tiếp một tác vụ không dựa vào tác vụ đang được đọc, tối đa hai tác vụ cùng lúc. Những gì bị trả lại đến với nó sau tác vụ đang làm. Với một nhóm bắt đầu trước v0.25.0, điều này áp dụng cho các tác vụ mà trưởng nhóm viết hoặc sửa từ đó trở đi.',
        ],
      },
      {
        heading: 'Đưa ra kết luận cho một tác vụ',
        intro:
          'Ở bước của bạn, ô của tác vụ ghi **cần bạn xem xét**, và điện thoại của bạn nhận một thông báo (**Hoàn tất**), như với tác vụ ở bước của trưởng nhóm, nơi bạn có thể trả lời thay trưởng nhóm.',
        steps: [
          'Mở tác vụ và đọc **Những gì nó đã thay đổi**.',
          'Ở **Kết luận của bạn**, cho biết nó có làm đúng như tác vụ yêu cầu không.',
          'Với mỗi vấn đề, nhấn **Thêm một phát hiện**: **Mức độ quan trọng** (**Nghiêm trọng**, **Quan trọng** hoặc **Nhỏ**), tệp và dòng nếu muốn, và **Điều gì sai**. Thêm những gì bạn không kiểm tra được, nếu có.',
          'Nhấn **Duyệt** để chuyển nó sang bước kế tiếp (hoặc xong), hoặc **Yêu cầu thay đổi** để trả nó về vai trò của nó kèm các phát hiện của bạn.',
        ],
        points: [
          'Yêu cầu thay đổi cần một phát hiện nghiêm trọng hoặc quan trọng, hoặc kết quả thiếu hay vượt quá yêu cầu của tác vụ. Bạn không thể duyệt kết quả có phát hiện nghiêm trọng, hoặc kết quả thiếu hay vượt quá yêu cầu của tác vụ.',
          'Ở bước của người khác, **Chấp nhận luôn** kết thúc việc xem xét tác vụ ở mọi bước, còn **Trả lại** đưa nó về vai trò của nó.',
          'Kết luận của bạn dành cho kết quả như bạn đã thấy. Nếu vai trò làm xong nó lần nữa trong lúc bạn đang xem, trang sẽ báo và giữ nguyên kết luận bạn đã nhập, cho đến khi bạn đọc lại những gì đã thay đổi và nhấn **Tôi đã đọc lại**.',
        ],
      },
      {
        heading: 'Cổng kiểm tra',
        intro:
          'Cổng kiểm tra của một mẫu là lệnh mà kết quả của tác vụ phải vượt qua, chẳng hạn `npm test`. Trưởng nhóm chạy nó trước khi gộp, trừ khi mẫu chọn **Mother Claude, sau mỗi tác vụ đã xong**.',
        points: [
          'Khi đó Mother Claude chạy nó trong worktree riêng của vai trò, trên máy tính này, mỗi lần vai trò làm xong một tác vụ, mỗi lúc một cổng kiểm tra. Ô của tác vụ ghi **đang kiểm tra**, và việc xem xét nó chờ cổng kiểm tra.',
          'Lần chạy đạt được thêm vào tác vụ ở **Bằng chứng, do Mother Claude chạy**, và việc xem xét bắt đầu. Lần chạy trượt, hoặc chạy quá giới hạn thời gian, trả tác vụ về vai trò của nó kèm phần cuối của những gì lệnh in ra.',
          'Trang của tác vụ hiện **Cổng kiểm tra, do Mother Claude chạy**: lần chạy gần nhất, phần cuối kết quả của nó và **Xem toàn bộ nhật ký**. **Dừng cổng kiểm tra** để việc xem xét tiếp tục mà không có nó; **Chạy lại cổng kiểm tra** cần ứng dụng máy tính hoặc một thiết bị bạn đã cho phép thao tác nguy hiểm.',
          'Ngoài cổng kiểm tra, một mẫu có thể có các **Kiểm tra** (**Thêm một lệnh kiểm tra**, trên **Gộp**), nhiều nhất sáu lệnh, mỗi lệnh có **Nó kiểm tra gì**, một **Thư mục** (**Mọi thư mục**, như cổng kiểm tra, hoặc một thư mục của nhóm), **Tác vụ được kiểm tra** và **Chỉ khi các tệp này thay đổi**: chẳng hạn `cargo test` chỉ khi `src-tauri/` thay đổi. Một lệnh kiểm tra vẫn chạy khi Mother Claude không biết được tác vụ đã thay đổi gì.',
          'Mother Claude chạy cổng kiểm tra, rồi từng lệnh kiểm tra hợp với tác vụ, lần lượt, trong cùng worktree, và dừng ở lệnh đầu tiên không đạt. Khi đó trang của tác vụ hiện **Các lệnh kiểm tra, do Mother Claude chạy**: từng phần với lệnh và kết quả của nó, và **Chưa chạy** cho phần nằm sau một lần trượt. **Dừng các lệnh kiểm tra** và **Chạy lại các lệnh kiểm tra** hoạt động như các nút của cổng kiểm tra.',
          'Một lệnh kiểm tra được đánh dấu **Trên toàn bộ thay đổi của một mục tiêu, trước bước xem xét cuối** chạy khi mọi tác vụ của mục tiêu đã xong và được gộp, trên nhánh của nhóm, trong một thư mục riêng của Mother Claude: bản checkout của bạn không bao giờ bị động đến, và các tệp git bỏ qua được giữ lại giữa các lần chạy, nên các thư viện phụ thuộc chỉ cài một lần. Mục tiêu ghi **Mother Claude đang chạy các lệnh kiểm tra**, và trang của nó hiện **Các lệnh kiểm tra trên toàn bộ thay đổi, do Mother Claude chạy**.',
          'Lần chạy đạt mở lần xem xét cuối của mục tiêu. Lần chạy trượt đến với trưởng nhóm kèm phần cuối của kết quả, để viết các tác vụ sửa, và các lệnh kiểm tra chạy lại khi chúng xong. **Dừng các lệnh kiểm tra** để lần xem xét cuối tiếp tục mà không có chúng.',
          'Đó là mã mà một vai trò vừa viết, chạy mà không ai duyệt từng lần: khi bắt đầu hoặc tiếp tục một nhóm như vậy, các lệnh của nó được hiện trước, của cổng kiểm tra và của từng lệnh kiểm tra, và bạn chỉ xác nhận nếu tin chúng.',
        ],
      },
      {
        heading: 'Kiểm tra trên các máy tính khác của bạn',
        intro:
          'Một lệnh kiểm tra có thể chạy trên một máy tính khác của bạn, nên một nhóm làm việc trên máy Mac cũng chứng minh được kết quả trên Windows. Mọi máy kiểm tra cùng một mã nguồn cùng lúc, và một tác vụ hay một mục tiêu chỉ đạt khi tất cả đều đạt.',
        steps: [
          'Ghép nối các máy tính và, trên máy kia, cấp cho máy này quyền **Chạy** (**Máy tính**, **Thay đổi**, đánh dấu **Chạy**). Máy đó cần có một bản sao của dự án.',
          'Trong mẫu, ở **Gộp**, chọn **Mother Claude, sau mỗi tác vụ đã xong** và **Thêm một lệnh kiểm tra**. Ở **Máy tính**, chọn một máy của bạn, hoặc **một máy Windows bất kỳ**.',
          'Bắt đầu nhóm. **Nơi các lệnh kiểm tra chạy** cho biết máy nào; nếu có nhiều máy phù hợp, bạn chọn một máy.',
          'Xác nhận các lệnh. Mỗi lệnh được hiện cạnh máy tính mà nó chạy trên đó, và không ai bị hỏi lại, ở đây hay ở đó.',
        ],
        points: [
          'Lệnh chạy ở đó trong một thư mục riêng của Mother Claude, với đúng mã nguồn cần kiểm tra: thư mục dự án trên máy đó không bao giờ bị động đến.',
          'Thư mục đó ban đầu không có những gì git bỏ qua, nên lệnh phải tự cài những gì nó cần trước: chẳng hạn `npm install-test`, lệnh này cài xong mới chạy các bài kiểm thử.',
          'Một lần trượt trả tác vụ về cho vai trò của nó kèm kết quả in ra trên máy đó. Trang của tác vụ và của mục tiêu hiện từng máy cùng các lệnh kiểm tra của nó, và **Nhật ký**.',
          'Một máy tính đang tắt không bao giờ làm một lệnh kiểm tra bị trượt. Các lệnh của nó chờ, nói rõ vì sao, và tự chạy tiếp khi máy trở lại. Sau mười phút, chúng nằm trong **Cần bạn**, và điện thoại của bạn nhận một thông báo (**Lỗi**).',
          '**Tiếp tục mà không có** máy đó khi bạn không muốn chờ. Đó không phải là đạt: mục tiêu ghi lại vĩnh viễn rằng nó chưa được kiểm tra ở đó và ai đã quyết định, và lần xem xét cuối đọc được điều đó. Không phiên nào quyết định được việc này.',
          'Máy đó liệt kê chúng trong **Máy tính › Hoạt động › Các lần chạy**, kèm nhóm mà chúng thuộc về.',
        ],
      },
      {
        heading: 'Gói cài đặt: những gì một mục tiêu tạo ra',
        intro:
          'Một lệnh kiểm tra trên toàn bộ thay đổi của một mục tiêu có thể mang về những gì nó tạo ra, chẳng hạn bộ cài đặt cho Windows và cho Mac, để bạn dùng thử ứng dụng trước khi đưa ra kết luận.',
        points: [
          'Trên một lệnh như vậy, ghi tên chúng ở **Tệp cần mang về**, mỗi dòng một mẫu glob, chẳng hạn `dist/*.msi`.',
          'Khi lệnh kiểm tra đạt, trang của mục tiêu có chúng ở **Gói cài đặt**, phía trên kết luận của bạn: mỗi tệp với dung lượng, máy tính và phiên bản mà nó được tạo từ đó, và mã SHA-256 để so sánh khi bạn chuyển tệp cho người khác.',
          '**Hiện trong Finder** (hoặc **Hiện trong File Explorer**) mở thư mục của chúng trên ứng dụng máy tính; điện thoại hoặc trình duyệt có **Lưu**.',
          'Chỉ những gì chính lần chạy đó tạo ra được lấy, tối đa 10 tệp và 1 GB, và không bao giờ lấy tệp có tên thường chứa bí mật. Những gì không được mang về đều được ghi ở đó.',
          '**Được tạo từ một phiên bản trước** nghĩa là thay đổi đã được sửa từ lúc đó: tệp mới sẽ thay thế khi các lệnh kiểm tra đạt trở lại. Chúng được giữ đến 30 ngày sau khi mục tiêu kết thúc.',
          'Mother Claude không bao giờ mở hay chạy tệp nào.',
        ],
      },
      {
        heading: 'Xem xét cuối và hoàn tất một mục tiêu',
        intro:
          'Khi các tác vụ của một mục tiêu đã xong và kết quả của chúng đã được gộp, nhóm xem xét toàn bộ thay đổi của nó, tính từ chỗ nhánh của nhóm đã ở khi kế hoạch được duyệt. Sau đó trưởng nhóm hoàn tất mục tiêu như mẫu quy định.',
        points: [
          'Lần xem xét cuối đi qua các bước xem xét của mẫu, rồi đến bạn khi nhóm hỏi bạn (**Lần xem xét cuối của mỗi mục tiêu**: **Hỏi tôi**). Mục tiêu ghi **Đang xem xét cuối**, rồi **Chờ kết luận cuối của bạn**, và điện thoại của bạn nhận một thông báo (**Kế hoạch**).',
          'Mở mục tiêu: ở **Xem xét cuối**, đọc **Những gì nó đã thay đổi** và đưa ra **Kết luận của bạn** như với một tác vụ, ở đây hoặc trên điện thoại. Nếu nhánh của nhóm đi tiếp trong lúc đó, kết luận của bạn chờ đến khi bạn đọc lại thay đổi, như với một tác vụ.',
          'Yêu cầu thay đổi đến với trưởng nhóm, người viết các tác vụ sửa; khi chúng xong, bước đã yêu cầu sẽ đọc lại thay đổi. Khi đã có yêu cầu thay đổi, **Duyệt như hiện tại** nhận thay đổi mà không cần các bản sửa.',
          'Khi được duyệt, mục tiêu ghi **Đã duyệt: trưởng nhóm hoàn tất**, và trưởng nhóm thực hiện **Bước hoàn tất**: kết quả ở lại trên nhánh của nhóm, hoặc trưởng nhóm gộp nó vào một nhánh khác, hoặc đẩy nó lên và mở một pull request. Trưởng nhóm tự chạy từng lệnh git hay gh: ở chế độ quyền có hỏi, mỗi lệnh là một thẻ, và **Cho phép và ghi nhớ…** có thể ghi nhớ nó.',
          'Việc gộp chỉ đóng được mục tiêu khi Mother Claude tìm thấy nó trong nhánh đích. Mục tiêu đã đóng giữ lại cách nó kết thúc: commit, nhánh mà nó được gộp vào, hoặc pull request.',
          'Với một pull request, mục tiêu đã đóng còn cho biết lần đẩy của trưởng nhóm để nhánh của nhóm ở đâu, theo những gì máy tính này thấy lần gần nhất (nhánh theo dõi từ xa của nó: Mother Claude không hỏi máy chủ nào): ở đúng commit mà lần xem xét đã duyệt, ở một commit khác, hoặc không có ở đó.',
        ],
      },
      {
        heading: 'Diễn biến của một mục tiêu, và đề xuất của trưởng nhóm',
        intro:
          'Trang của một mục tiêu cho biết nó đã diễn ra thế nào, hoặc đến giờ ra sao, và trưởng nhóm muốn thay đổi gì trong nhóm khi đã đóng mục tiêu.',
        points: [
          '**Diễn biến** đếm **Tác vụ**, những tác vụ được chấp nhận ngay **Lần duyệt đầu**, số lần chúng **Bị trả lại** ở từng bước, **Kiểm tra không đạt**, **Phiên mới**, **Phán quyết**, số lần nó **Cần đến bạn**, **Thời gian** và **Chi phí ước tính**, rồi đến phần của từng vai trò, kèm thời gian nó **Đã làm** và các tác vụ của nó **Đã chờ**.',
          '**Thời gian đã đi vào đâu** cho biết các tác vụ của mục tiêu ở trong tình trạng nào, lâu nhất ở trên: **Đang làm**, **Làm lại** sau một lần xem xét, **Đang được xem xét**, **Chờ người xem xét**, chờ trưởng nhóm, chờ bạn, hoặc chờ vai trò của nó. Bên dưới là dãy tác vụ dài nhất chạy lần lượt: dãy đó quyết định mục tiêu xong sớm đến đâu, kèm ước tính phần còn lại.',
          'Một vai trò chỉ bị đánh dấu khi kết quả của nó rõ ràng kém hơn phần còn lại của nhóm: từ năm tác vụ đã được xem xét trở lên, và bị trả lại thường hơn mức mà may rủi giải thích được.',
          'Khi đóng một mục tiêu, trưởng nhóm có thể đề xuất tối đa năm thay đổi, ở **Trưởng nhóm đề xuất**: một dòng cho chỉ dẫn của một vai trò, số vòng xem xét, một bước xem xét hoặc một lệnh kiểm tra, mỗi cái kèm lý do.',
          '**Áp dụng** thay đổi nhóm như chính bạn thay đổi, với cùng các bước kiểm tra: lệnh của một lệnh kiểm tra được hiện ra trước (**Áp dụng và cho chạy**). Đánh dấu **Cả trong mẫu “…”** để lưu nó vào cả mẫu mà nhóm được tạo ra từ đó, thành một phiên bản mới. **Bỏ qua** để nhóm giữ nguyên.',
          'Một đề xuất không bao giờ đổi chế độ quyền, máy tính, tài khoản, ngân sách, hay các tệp và công cụ mà một vai trò được dùng. Áp dụng một đề xuất cần ứng dụng máy tính hoặc một thiết bị đã ghép đôi.',
        ],
      },
      {
        heading: 'Nhắn cho các vai trò của nhóm',
        intro:
          'Các vai trò nhắn cho nhau qua Mother Claude (`team_send`), trên máy tính này và các máy khác của bạn, mà không cần hỏi bạn. **Luồng trao đổi** trên trang của nhóm hiện những gì chúng đã viết, mới nhất ở trên, và bạn cũng viết vào đó.',
        steps: [
          'Ở **Luồng trao đổi**, chọn **Đến**: trưởng nhóm, một vai trò khác, hoặc **Mọi vai trò**.',
          'Tùy chọn: chọn **Về tác vụ**.',
          'Viết tin nhắn và nhấn **Gửi**. Với bàn phím, Enter để gửi và Shift+Enter để xuống dòng.',
        ],
        points: [
          'Vai trò có phiên đang chạy nhận tin nhắn ngay; vai trò không chạy sẽ nhận khi nó khởi chạy. Tin nhắn của bạn và của trưởng nhóm sẽ khởi chạy một vai trò đã dừng, khi công suất cho phép. Câu trả lời dưới ô nhập cho biết ai đã nhận và ai sẽ nhận sau.',
          'Tin nhắn gửi đến một phiên đang tạm dừng sẽ chờ đến khi phiên tiếp tục; nó không bao giờ kết thúc việc tạm dừng.',
          'Vai trò chạy không hỏi quyền chỉ nhận tin nhắn từ ứng dụng máy tính hoặc từ thiết bị bạn đã cho phép thực hiện thao tác nguy hiểm; ô nhập sẽ báo trước khi bạn gửi.',
          'Chạm vào số tác vụ của một tin nhắn để mở tác vụ đó.',
        ],
      },
      {
        heading: 'Phiên vai trò',
        points: [
          'Vai trò có việc sẽ bắt đầu với tác vụ gấp nhất của nó, khi công suất cho phép; vai trò đang rảnh nhận tác vụ kế tiếp. Khi không còn việc, nó dừng sau số phút rảnh mà mẫu quy định, không bao giờ dừng giữa lượt. Cuộc trò chuyện của nó được giữ lại.',
          '**Dừng**, **Bắt đầu** và **Tiếp tục** trên ô của một vai trò chỉ tác động lên vai trò đó.',
          'Chạm vào phiên của vai trò để mở và nhắn tin cho nó như mọi phiên khác.',
          'Vai trò phải chờ sẽ hiện **Đang chờ** kèm lý do; **Nhóm › Công suất** liệt kê mọi vai trò đang chờ, và vì sao.',
          'Vai trò dừng giữa các lượt khi đang giữ một tác vụ mà chưa có kết quả sẽ được hỏi kết quả một lần; nếu nó lại dừng mà vẫn không có, tác vụ chuyển cho trưởng nhóm quyết định. Ô của nó ghi **Đã được hỏi kết quả**. Trưởng nhóm được nhắc một lần về từng việc đang chờ nó.',
          'Vai trò ngồi im 20 phút dù còn việc của mình sau lời nhắc đó, hoặc không có dấu hiệu hoạt động trong lượt của nó suốt 30 phút, sẽ làm nhóm bị đình trệ: **Cần bạn** hiện **Bị đình trệ**, và **Xem vai trò** hiện ô của nó, nơi ghi nó đã im lặng bao lâu.',
          'Vai trò đã hỏi một phiên khác và đang chờ câu trả lời thì ghi điều đó trên thẻ của mình: chờ câu trả lời của ai, trên máy tính nào, từ khi nào và đã hỏi gì. Nhấn vào tên để mở phiên đó.',
          'Ở mỗi bước công việc (lập kế hoạch cho một mục tiêu, làm một tác vụ, xem xét, hoàn tất), vai trò đọc một danh sách kiểm tra đi kèm Mother Claude, như nhau trên mọi máy tính.',
        ],
        links: [{ label: 'Xem Công suất, định tuyến và ngân sách', path: '/help/capacity' }],
      },
      {
        heading: 'Tệp của từng vai trò',
        points: [
          'Mỗi vai trò chỉ được sửa các tệp mà mẫu giao cho nó (danh sách **sở hữu …**); vai trò chỉ đọc thì không sửa gì. Lần ghi bị từ chối sẽ hiện thông báo, và ô của vai trò đếm số **lần bị chặn**.',
          'Đây là hàng rào, không phải môi trường cách ly (sandbox): ghi qua script, công cụ build hay git sẽ không bị chặn.',
          'Vai trò dùng worktree làm việc trong `<project>/.claude/worktrees/<role>` trên nhánh riêng, được Mother Claude giữ lại. Trưởng nhóm sẽ gộp các nhánh.',
          'Các vai trò khác dùng chung thư mục làm việc. **Những gì nó đã thay đổi** chỉ hiện các tệp của riêng nhiệm vụ đó, dù đã commit hay chưa, và trưởng nhóm commit những gì mình chấp nhận.',
        ],
        tips: ['Thêm `.claude/worktrees/` vào `.gitignore` của bạn.'],
      },
      {
        heading: 'ChatGPT trong một nhóm',
        intro:
          'Claude chạy mọi vai trò, trừ khi bạn chọn khác. ChatGPT có thể chạy bất kỳ vai trò nào trừ trưởng nhóm: hợp với các vai trò viết, vẽ hoặc cho ý kiến thứ hai.',
        steps: [
          'Trong **Bắt đầu một nhóm**, đặt **Người chạy** của một vai trò là **ChatGPT**. Để giữ lựa chọn đó, hãy đặt trong mẫu (chọn vai trò, rồi **Người chạy**).',
          'Đọc dòng nêu tên các vai trò do ChatGPT chạy và gói ChatGPT được dùng. Những gì chúng đọc sẽ được gửi đến OpenAI: tác vụ của chúng, những gì các vai trò khác viết cho chúng và các tệp của dự án.',
          'Nhấn **Bắt đầu nhóm**.',
        ],
        points: [
          'Vai trò này nhận tác vụ từ cùng một bảng, nộp kết quả, đánh giá và viết cho các vai trò khác như mọi vai trò. Ô của nó ghi **ChatGPT**, và bạn có thể mở cuộc trò chuyện của nó để viết cho nó.',
          'Nó chỉ sửa các tệp của chính vai trò đó, không hỏi bạn. Mọi thay đổi khác bị từ chối và nó được cho biết lý do. Một lệnh cần nhiều hơn quyền đọc sẽ là một thẻ chờ bạn duyệt.',
          'Nó không build và không commit gì: trưởng nhóm commit những gì nó để lại. Dù vậy, mỗi tác vụ vẫn cho thấy những gì nó đã thay đổi.',
          'Một mẫu có thể để ngỏ lựa chọn này: **ChatGPT nếu có máy cài sẵn, nếu không thì Claude**. **Bắt đầu một nhóm** cho thấy mỗi vai trò được giao cho ai, và bạn vẫn đổi được. Trong **Marketing campaign**, hai vai trò viết để ngỏ như vậy, còn vai trò thiết kế là của ChatGPT.',
          'Nó chạy trên máy có ChatGPT. Nếu đó là máy khác, nó làm việc ở đó trên một bản sao của dự án (dự án phải nằm trong git), và kết quả trở về dưới dạng một nhánh. Máy đó cần cấp cho máy này quyền **Chạy** và **Điều khiển**.',
          'Khi gói đã dùng hết, Claude giữ vai trò đó cho đến khi dùng lại được, và làm tiếp tác vụ đang dở. Ô của vai trò ghi rõ đến khi nào. **Giữ Claude** để Claude giữ luôn. Trưởng nhóm được báo, vì hình ảnh phải chờ.',
          'Vai trò nào nhất định phải là ChatGPT thì có thể chờ: trong phần cài đặt của nó, chọn **Vai trò chờ ChatGPT**. Nó cũng chờ khi ChatGPT bị tắt hoặc chưa đăng nhập. Nó tự làm tiếp trong cùng cuộc trò chuyện, và sau mười phút điện thoại của bạn được báo.',
          'Các tác vụ của nó được tính vào gói ChatGPT: không có giá trong **Hoạt động** hay trong các báo cáo.',
        ],
        links: [{ label: 'Xem Trò chuyện với ChatGPT', path: '/help/chatgpt' }],
      },
      {
        heading: 'Các phiên nhóm được hỏi',
        intro:
          'Một phiên bạn đang có thường biết điều nhóm cần: sản phẩm, dự án, khách hàng. Hãy nêu phiên đó, và các vai trò của nhóm sẽ tự hỏi nó.',
        steps: [
          'Trong **Bắt đầu một nhóm**, mở **Các phiên nhóm được hỏi**.',
          'Tìm phiên theo tên hoặc dự án rồi thêm vào, tối đa 8 phiên, trên máy này hoặc một máy đã ghép đôi.',
          'Bắt đầu nhóm. Để thay đổi về sau, nhấn **Đổi…** cạnh **Được hỏi** trên trang của nhóm.',
        ],
        points: [
          'Phiên đó giữ nguyên và tiếp tục làm việc cho bạn. Nhóm chỉ đọc những gì phiên đã viết và đặt câu hỏi: không giao tác vụ, không dừng và không khởi động lại nó. Khi phiên đó đang tạm dừng, nhóm không hỏi nó.',
          'Nêu tên phiên là bạn đã đồng ý: bạn không bị hỏi cho từng câu hỏi. Một tin nhắn gửi đến phiên đó, những gì công cụ của nó đã làm, hoặc một câu hỏi cho phiên khác vẫn là một thẻ chờ bạn.',
          'Khi ChatGPT chạy một vai trò, câu trả lời của phiên có thể đến ChatGPT, tức là được gửi đến OpenAI. Những gì một vai trò hỏi một cuộc trò chuyện ChatGPT cũng vậy. Trang bắt đầu nhóm nói rõ điều này.',
          'Một phiên chạy không hỏi quyền được đánh dấu ở nơi bạn thêm nó: nó làm theo điều một vai trò yêu cầu mà không hỏi bạn.',
          'Khi bạn tạm dừng những gì được phép mà không hỏi, các câu hỏi của nhóm cũng là thẻ.',
        ],
      },
      {
        heading: 'Công cụ của ứng dụng khác',
        intro:
          'Một vai trò có thể làm việc với một ứng dụng của bạn mà Claude Code kết nối qua máy chủ MCP: một xưởng phim, một trình theo dõi vấn đề, một cửa hàng. Mẫu nêu các công cụ mà vai trò dùng, còn bạn chọn công cụ nào chạy không cần hỏi.',
        steps: [
          'Trong **Bắt đầu một nhóm**, xem mục **Công cụ của ứng dụng khác**. Mục này có khi mẫu nêu công cụ.',
          'Đánh dấu những công cụ nhóm được dùng mà không hỏi bạn mỗi lần, hoặc nhấn **Tất cả** cho cả một ứng dụng.',
          'Bắt đầu nhóm. Để thay đổi về sau, nhấn **Đổi…** cạnh **Công cụ của ứng dụng khác** trên trang của nhóm: thay đổi có hiệu lực ngay.',
        ],
        points: [
          'Công cụ bạn không đánh dấu sẽ hỏi bạn ở mỗi lần gọi. Lần gọi nhắc tới nơi Mother Claude canh giữ, như cài đặt của Claude Code, cũng vậy, và mọi lần gọi khi bạn tạm dừng những gì được phép mà không hỏi.',
          'Vai trò ở chế độ **Bỏ qua quyền** không hỏi gì cả: nó dùng mọi công cụ, dù có đánh dấu hay không.',
          'Lưu hay nhập một mẫu không cho phép điều gì: chỉ bạn cho phép, khi bắt đầu nhóm hoặc trên trang của nhóm. Việc này cần ứng dụng máy tính, hoặc một thiết bị bạn đã cho phép thực hiện thao tác nguy hiểm.',
          'Khi một tài khoản không có máy chủ MCP tên như vậy, trang bắt đầu nhóm nói rõ. Hãy thêm máy chủ đó vào Claude Code trước, nếu không mọi lần gọi đều thất bại.',
          'Bạn nêu các công cụ trong trình soạn mẫu, theo đúng tên của chúng (`mcp__studio__film_status`), mỗi công cụ kèm việc nó dùng để làm và ai dùng.',
          'Chúng dành cho các vai trò do Claude chạy. ChatGPT có các máy chủ riêng.',
        ],
      },
      {
        heading: 'Công việc chờ một điều bên ngoài',
        intro:
          'Có công việc chờ một điều mà nhóm không tự làm được: một bản dựng phim, một lần triển khai, một lần duyệt trong ứng dụng khác. Vai trò tạm gác tác vụ đến một giờ nhất định rồi xem lại.',
        points: [
          'Trong lúc đó không có gì chạy cho nó và không ai bị nhắc. Ô của nó ghi **xem lại lúc 14:30**, và tác vụ cho biết nó chờ điều gì.',
          'Nhấn **Xem lại ngay** trên tác vụ để vai trò tiếp tục ngay, kèm một ghi chú nếu bạn muốn.',
          'Khi nó chờ bạn, **Cần bạn** cho biết bạn cần làm gì ở nơi khác, kèm liên kết đến chỗ đó, và điện thoại của bạn được báo một lần. Hãy làm việc đó, rồi nhấn **Xong**: công việc tiếp tục ngay. Nếu không, nó tự tiếp tục khi vai trò xem lại. Việc đó ở lại trong danh sách cho đến khi bạn hoặc vai trò nói là đã xong.',
          'Vai trò giữ tác vụ. Trong lúc đó nó làm tác vụ khác nếu nó nói là làm được: tối đa năm tác vụ cùng chờ như vậy, và mỗi tác vụ trở lại với nó đúng giờ. Vai trò làm việc trong worktree riêng thì không nhận tác vụ khác, vì tác vụ tiếp theo sẽ chồng lên tác vụ này. Muốn làm hai việc như vậy cùng lúc, hãy cho mẫu hai vai trò cùng loại.',
        ],
      },
      {
        heading: 'Phim và các tệp khác trong kết quả',
        intro:
          'Trong **Kết quả** của một mục tiêu, và trên từng tác vụ, một bộ phim hoặc bản ghi âm mà nhóm giao được phát ngay tại chỗ, trên điện thoại cũng vậy.',
        points: [
          'Phim MP4 và WebM cùng bản ghi âm M4A, MP3 và WAV phát được, và bạn có thể tua, dù tệp lớn đến đâu.',
          '**Lưu thành…** lưu mọi tệp mà một tác vụ giao, kể cả tệp Mother Claude không hiển thị, như một trang web hay một tệp PDF.',
          'Phim ở máy tính khác được đưa về đây khi bạn nhấn **Đưa về đây** hoặc **Lưu thành…**: trang cho biết đã về được bao nhiêu.',
          'Nếu trình duyệt của bạn không phát được, hãy lưu lại rồi mở bằng một trình phát.',
        ],
      },
      {
        heading: 'Ví dụ: một chiến dịch từ phiên bạn đang có',
        intro:
          'Một phiên của bạn đang làm một sản phẩm. Bạn muốn có các bài đăng về sản phẩm đó, kèm ảnh, và tự mình đăng.',
        steps: [
          'Nhấn **Bắt đầu một nhóm** và chọn **Marketing campaign**. Tạo thư mục cho chiến dịch bằng **Dự án mới…**.',
          'Ở **Bắt đầu từ một ví dụ:**, nhấn **Posts about a product one of your sessions knows**, rồi ghi trong bản yêu cầu sản phẩm nào và các kênh nào.',
          'Ở **Các phiên nhóm được hỏi**, thêm phiên của sản phẩm.',
          'Xem **Vai trò**: Claude dẫn dắt, nghiên cứu và kiểm tra; ChatGPT viết và vẽ, trên máy của bạn có ChatGPT. Nhấn **Bắt đầu nhóm**.',
          'Nhóm hỏi phiên đó để lấy thông tin rồi viết kế hoạch. Hãy phê duyệt khi nhóm hỏi bạn.',
          'Mở mục tiêu: các bài đăng và ảnh nằm ở **Kết quả**, đều đã được người duyệt thương hiệu kiểm tra. Sao chép hoặc lưu lại, rồi đăng ở nơi bạn muốn.',
        ],
        points: [
          'Nhóm không đăng gì cả.',
          'Nếu không máy nào của bạn có ChatGPT, hãy giao vai trò thiết kế cho Claude khi bắt đầu: khi đó nó mô tả từng ảnh thay vì vẽ.',
          'Một ảnh dùng gói ChatGPT bằng khoảng ba đến năm câu trả lời. Khi gói đã dùng hết, Claude làm tiếp phần chữ, còn hình ảnh phải chờ.',
        ],
      },
      {
        heading: 'Một vai trò trên máy tính khác',
        intro:
          'Một vai trò có thể chạy trên một máy tính khác của bạn: trưởng nhóm lên kế hoạch trên máy Mac trong khi một vai trò Windows làm việc trên máy PC, trên cùng một bảng tác vụ.',
        steps: [
          'Trên máy tính sẽ chạy vai trò, cấp cho máy này quyền **Chạy** trong **Máy tính**.',
          'Trong mẫu, thêm `"machine": "DESKTOP-PC"` cho vai trò (tên một máy đã ghép đôi, hoặc `os:windows` cho một máy Windows bất kỳ), hoặc chọn **Máy tính** của nó khi bắt đầu nhóm.',
          'Bắt đầu nhóm. Vai trò khởi chạy trên máy đó khi có việc.',
        ],
        points: [
          'Ở đó nó làm việc trong một worktree riêng, với mã nguồn của dự án này. Bản sao của bạn ở đó không bị động đến.',
          'Các tác vụ của nó nằm trên bảng này. Khi xong một tác vụ, kết quả của nó quay về đây thành một nhánh riêng của tác vụ đó, `mother-claude/<computer>/<team>/<role>-<task>`, được ghi trên tác vụ; trưởng nhóm xem xét rồi gộp nhánh đó. Dù nhánh đã được gộp hay chưa, tác vụ tiếp theo vẫn bắt đầu từ mã mới hơn của bạn.',
          'Ô của nó ghi **trên DESKTOP-PC**, kèm lý do nó phải chờ hoặc không khởi chạy được. **Nhóm › Công suất** của máy kia tính phiên này, không phải của máy này; máy này liệt kê nó riêng, trong mục **Trên các máy tính khác của bạn**, kèm quyết định gần nhất của máy kia.',
          'Nó nhắn cho trưởng nhóm và các vai trò khác trong luồng trao đổi của nhóm, và đọc những gì họ viết, khi cả hai máy đều chạy phiên bản Mother Claude này; cho đến lúc đó, nó ghi lên tác vụ của mình.',
          'Vai trò có thư mục nằm trên máy đó làm việc ngay trong chính thư mục đó (trong một worktree riêng ở đó nếu vai trò dùng worktree): không có gì được sao chép theo chiều nào, và kết quả của nó ở lại đó. Máy đó cần cấp cho máy này quyền **Chạy** và **Điều khiển**, và Claude Code ở đó phải tin cậy thư mục này. Mother Claude không bao giờ đặt lại hay xóa thư mục đó.',
          'Khi phiên của nó đã dừng, tin nhắn bạn gửi cho nó từ máy nào cũng khởi chạy lại nó với các thiết lập của vai trò, rồi đến được với nó. Nếu máy kia chưa thể chạy nó lúc này, tin nhắn bị từ chối kèm lý do.',
          'Máy kia liệt kê nó trong **Máy tính › Hoạt động › Vai trò trong nhóm**, nơi **Dừng** và **Gỡ bỏ** tác động lên nó ở đó.',
        ],
        links: [{ label: 'Xem “Giao tác vụ cho máy tính khác”', path: '/help/machines-task' }],
      },
      {
        heading: 'Chia một nhóm ra các máy của bạn',
        intro:
          'Khi đã ghép đôi các máy khác, các vai trò của một nhóm có thể chạy ở nơi còn nhiều chỗ nhất, để không máy nào phải gánh tất cả.',
        steps: [
          'Trên mỗi máy được phép nhận việc, cấp cho máy này quyền **Chạy** trong **Máy tính**.',
          'Trong **Bắt đầu một nhóm**, chọn **Chia các vai trò của nhóm ra các máy của bạn**. Lựa chọn này được nhớ cho từng mẫu.',
          'Bắt đầu nhóm. Mỗi vai trò nhận máy của mình khi khởi chạy lần đầu, và ô của nó cho biết máy nào và vì sao.',
        ],
        points: [
          'Chỗ trống là bộ nhớ còn trống, bộ xử lý đang rảnh và giới hạn số phiên vai trò của máy đó. Khi máy này còn nhiều chỗ bằng máy kia, vai trò ở lại đây.',
          'Một vai trò ở lại máy nó đã khởi chạy: cuộc trò chuyện của nó nằm ở đó. Trưởng nhóm luôn ở cùng nhóm. Để giữ một vai trò ở lại đây, chọn **máy Mac này** (hoặc **máy PC này**) làm **Máy tính** của nó khi bắt đầu.',
          'Khi máy được chọn rốt cuộc không nhận được, máy tiếp theo được thử ngay.',
          'Để đưa một vai trò đến máy có một chương trình, chọn **Máy có Docker** (hoặc chương trình khác) làm **Máy tính** của nó, ở trang bắt đầu hoặc trong mẫu.',
          'Máy chưa có dự án sẽ nhận mã nguồn cùng với việc, trong một thư mục riêng của Mother Claude. Kết quả quay về đây thành một nhánh để trưởng nhóm gộp. Một thư mục không nằm trong git, hoặc chỉ là một phần của một kho mã, ở lại đây cùng các vai trò của nó.',
          'Khi không máy nào nhận được một vai trò, nó chờ và ô của nó cho biết mỗi máy thiếu gì.',
          '**Các vai trò của nhóm chạy** trên trang của nhóm thay đổi điều này cho những vai trò chưa khởi chạy. **Nhóm › Công suất › Cài đặt** đặt sẵn cho các nhóm mới, và **Công suất** cho thấy chỗ trống trên mỗi máy.',
        ],
        links: [{ label: 'Xem Mỗi máy có gì', path: '/help/machines-setup' }],
      },
      {
        heading: 'Giao vai trò cho một phiên đang chạy sẵn',
        steps: ['Trên một vai trò đang không chạy, mở **Giao cho phiên…**.', 'Chọn phiên.'],
        points: [
          '**Bắt đầu ở nơi khác** liệt kê các phiên mở từ terminal hoặc trình soạn thảo đang làm việc trong thư mục của vai trò. Phiên đó cần plugin Mother Claude (**Phiên bắt đầu ở nơi khác**). Mother Claude báo cho phiên về các tác vụ của nó nhưng không bao giờ khởi chạy hay dừng nó. **Nhả vai trò** để trả lại vai trò; các tác vụ của nó quay về bảng.',
          '**Do Mother Claude chạy** liệt kê các phiên do Mother Claude chạy ngay trong chính thư mục của vai trò. Sau khi bạn xác nhận, phiên được khởi động lại giữa hai lượt để thành phiên của vai trò: vẫn cuộc trò chuyện đó, với mô hình, chế độ quyền và chỉ dẫn của vai trò. Từ đó trở đi, nhóm bắt đầu và dừng phiên này như mọi phiên vai trò khác.',
          'Vai trò làm việc trong worktree riêng chỉ nhận phiên bắt đầu ở nơi khác: Claude Code tạo worktree khi phiên của chính vai trò bắt đầu, nên hãy nhấn **Bắt đầu** trên vai trò đó.',
          'Nếu lúc này phiên chưa thể nhận vai trò (Claude đang làm việc trong phiên, phiên đang tạm dừng, đã hết công suất), không có gì bị dừng và bạn sẽ thấy lý do. Nếu phiên không khởi động được với vai trò, nó chạy lại như trước.',
        ],
      },
      {
        heading: 'Thay đổi một nhóm đang chạy',
        intro:
          'Một nhóm đang chạy có thể nhận vai trò mới, bỏ bớt vai trò, và được thay đổi vai trò cùng các thiết lập của nó mà không cần dừng.',
        steps: [
          'Trên trang của nhóm, nhấn **Thay đổi nhóm**, hoặc nút bút chì trên ô của một vai trò.',
          'Nhóm mở ra dưới dạng sơ đồ mẫu: thêm một vai trò, thay đổi một vai trò (mô hình, mức nỗ lực, chế độ quyền, các tệp, chỉ dẫn, ngân sách, máy tính hoặc tài khoản) hoặc xóa một vai trò, và thay đổi thiết lập của nhóm trên **Gộp**, **Xem xét** hoặc khi không chọn gì (ai duyệt, các bước xem xét, cổng kiểm tra và các lệnh kiểm tra, bước hoàn tất).',
          'Nhấn **Lưu thay đổi**. Khi thay đổi khiến Mother Claude chạy một lệnh mới, của cổng kiểm tra hay của một lệnh kiểm tra, **Cho chạy lệnh và lưu** hiện mọi lệnh trước.',
        ],
        points: [
          'Một vai trò có phiên đang chạy nhận ngay mô hình hoặc mức nỗ lực khác, và lựa chọn đó có hiệu lực từ lúc ấy; **Theo quy tắc** trả lại việc chọn cho quy tắc chọn mô hình của bạn. Vai trò nhận mọi thay đổi khác ở lần khởi động tiếp theo, được báo toàn bộ chỉ dẫn mới. Một vai trò chỉ chuyển sang thư mục, máy tính hoặc tài khoản khác, hoặc bị bỏ, khi phiên của nó đã dừng và không còn gì của nó đang chạy hay đang chờ.',
          'Việc này cần ứng dụng máy tính hoặc một thiết bị đã ghép đôi; một vai trò không cần hỏi quyền, một vai trò chuyển sang máy tính khác hoặc một cổng kiểm tra hay các lệnh kiểm tra do Mother Claude chạy còn cần quyền thao tác nguy hiểm.',
          'Mỗi lần lưu giữ lại thiết lập của nhóm như trước đó, 20 bản gần nhất: **Phiên bản cũ**, trong sơ đồ của nhóm, liệt kê chúng kèm thay đổi đã thay thế từng bản, và **Quay lại bản này** nạp một bản, để lưu như mọi thay đổi.',
        ],
      },
      {
        heading: 'Một vai trò trưởng nhóm đề nghị',
        intro:
          'Khi nhóm thiếu một vai trò, trưởng nhóm có thể đề nghị thêm: vai trò để làm gì, vì sao, chỉ dẫn của nó và các tệp nó được sửa.',
        steps: [
          'Dòng của nó ở **Cần bạn** ghi **Vai trò được đề nghị**; nhấn **Chấp thuận hoặc từ chối**.',
          'Đọc vai trò như trưởng nhóm đề nghị, và **Chỉ dẫn của vai trò**.',
          'Tùy chọn: viết **Điều bạn nhắn trưởng nhóm (không bắt buộc)**.',
          'Nhấn **Thêm vai trò** để thêm nó vào nhóm, hoặc **Từ chối**.',
        ],
        points: [
          'Trưởng nhóm nghe câu trả lời của bạn ngay, hoặc ở lần khởi động tiếp theo. Mỗi lúc nó có thể có tối đa ba đề nghị đang mở.',
          'Một nhóm có thể để trưởng nhóm tự thêm các vai trò nó đề nghị: **Ai chấp thuận vai trò trưởng nhóm đề nghị** trong thiết lập của mẫu.',
          'Trưởng nhóm không bao giờ đề nghị một vai trò không cần hỏi quyền, trên máy tính khác, dưới tài khoản khác hoặc có ngân sách: những điều đó vẫn do bạn đặt, bằng **Thay đổi nhóm**.',
        ],
      },
      {
        heading: 'Nhiều nhóm, một ứng dụng',
        intro:
          'Một ứng dụng quá lớn với một nhóm được chia cho nhiều nhóm. Một nhóm dẫn dắt, và mỗi nhóm khác làm một phần: một mô-đun của cùng kho mã, hoặc một ứng dụng nhỏ có kho mã riêng.',
        points: [
          'Trưởng nhóm của nhóm dẫn dắt viết tác vụ cho một nhóm thay vì cho một vai trò. Tác vụ trở thành một mục tiêu trên bảng của nhóm đó, bắt đầu từ mã mới nhất của ứng dụng: trưởng nhóm đó lập kế hoạch, và các vai trò của nhóm thực hiện.',
          'Kế hoạch và câu hỏi của nhóm được chuyển cho trưởng nhóm dẫn dắt, người chuyển cho bạn những gì chỉ bạn mới quyết định được. Bạn có thể tự trả lời bất cứ lúc nào.',
          'Kết quả của nhóm quay về nhóm dẫn dắt dưới dạng một nhánh. Các kiểm tra và bước xem xét của nhóm dẫn dắt đọc nó, trưởng nhóm gộp nó, và những gì dựa trên nó khi đó mới bắt đầu. Khi họ yêu cầu thay đổi, mục tiêu được mở lại. Nhóm có kho mã riêng thì được xem xét ngay tại đó.',
          'Mỗi nhóm chỉ thay đổi các tệp mình phụ trách: Mother Claude từ chối thay đổi ở nơi khác của mọi vai trò trong nhóm, kể cả trưởng nhóm.',
          'Một nhóm dẫn dắt tối đa tám nhóm, và nhóm làm việc cho nhóm khác thì không dẫn dắt nhóm nào.',
        ],
        tips: [
          'Một nhóm sẽ rẻ hơn khi mỗi vai trò có thể phụ trách một mô-đun, tới khoảng ba mô-đun: mỗi nhóm thêm vào là thêm một trưởng nhóm và một lần xem xét cuối. Nhiều nhóm có lợi khi mỗi mô-đun có các tính năng riêng cần lập kế hoạch, xây dựng và kiểm thử cùng lúc.',
        ],
        links: [
          { label: 'Xem Làm một ứng dụng với một hoặc nhiều nhóm', path: '/help/teams-apps' },
        ],
      },
      {
        heading: 'Xem và điều khiển toàn bộ ứng dụng',
        intro:
          'Trên trang của nhóm dẫn dắt, **Ứng dụng** liệt kê mọi nhóm của ứng dụng: các mục tiêu, tiến độ từng mục tiêu, ai đang làm và chi phí.',
        points: [
          'Mỗi mục tiêu cho biết đang đến lượt ai: trước hết là bạn, rồi đến điều một trưởng nhóm phải quyết định, rồi đến việc đang làm. Bên dưới là các tác vụ chờ được giao cho nhóm đó, và chúng đang chờ gì.',
          '**Cần bạn** trên trang đó có mọi điều các nhóm đang chờ bạn, mỗi mục kèm tên nhóm. Mục của nhóm khác mở trên trang của nhóm đó.',
          '**Tạm dừng tất cả**, **Tiếp tục tất cả** và **Dừng tất cả** áp dụng cho mọi nhóm cùng lúc. Nhóm bạn đã tạm dừng riêng vẫn tạm dừng khi các nhóm khác tiếp tục.',
          'Các trưởng nhóm viết cho nhau, và không ai khác viết sang nhóm khác. Tin nhắn có trong luồng trao đổi của cả hai nhóm.',
          'Nêu tên các tệp mà các nhóm thống nhất với nhau, ví dụ `contracts/**`, ở **Tệp các nhóm dùng chung (mỗi dòng một mục)**: trong mẫu, hoặc bằng **Thay đổi nhóm** khi nhóm đang chạy. Khi nhóm dẫn dắt thay đổi một tệp như vậy, mỗi nhóm đang làm việc được báo, và kết quả bàn giao mà thiếu thay đổi đó sẽ ghi rõ.',
        ],
      },
      {
        heading: 'Kiểm tra chung các ứng dụng nhỏ có kho mã riêng',
        intro:
          'Mỗi ứng dụng nhỏ có thể qua các kiểm tra của riêng nó mà vẫn không khớp với những phần khác. Vì vậy các kiểm tra trên toàn bộ một mục tiêu của nhóm dẫn dắt chạy trên ứng dụng được ghép lại.',
        points: [
          'Mother Claude đặt phiên bản của mỗi ứng dụng nhỏ mà trưởng nhóm dẫn dắt đã chấp nhận vào thư mục của nó, trong một thư mục của riêng Mother Claude. Không kho mã nào của bạn bị thay đổi.',
          'Ứng dụng nhỏ chưa có gì được chấp nhận được đưa vào như trước khi nhóm của nó làm việc. Ứng dụng chưa ai bắt đầu, hoặc chưa ai cho biết vị trí, thì không được đưa vào.',
          'Trong các kiểm tra của một mục tiêu, **Đã chạy trên ứng dụng được ghép lại từ các phần** liệt kê phiên bản của từng phần đã được dùng.',
          'Trên máy tính khác, các kiểm tra chạy theo cùng cách. Chỉ dự án của nhóm dẫn dắt cần có ở đó.',
        ],
      },
      {
        heading: 'Bắt đầu một nhóm làm việc cho nhóm khác',
        steps: [
          'Trên trang của nhóm dẫn dắt, ở **Ứng dụng**, nhấn **Bắt đầu** cạnh một phần mà mẫu của nhóm nêu tên. Hoặc nhấn **Bắt đầu một nhóm** ở thẻ bất kỳ, và chọn nhóm dẫn dắt ở **Làm việc cho một nhóm khác**.',
          'Ở **Nơi nhóm làm việc**, chọn một bản sao dự án của nhóm dẫn dắt (chỉ tạo được trên ứng dụng máy tính), hoặc một thư mục của bạn nếu nhóm có kho mã riêng.',
          'Với bản sao, kiểm tra **Tên của bản sao** và thư mục của nó. Các dòng bên dưới cho biết nó cần bao nhiêu chỗ và những gì không được mang theo.',
          'Ở **Những gì nhóm phụ trách ở đó (mỗi dòng một mục)**, liệt kê các tệp mà vai trò của nhóm được thay đổi, ví dụ `src/pay/**`.',
          'Nếu nhóm có kho mã riêng, cho biết ở **Vị trí của nhóm trong toàn bộ ứng dụng** nó nằm tại thư mục nào, ví dụ `apps/pay`.',
          'Ở **Kế hoạch và câu hỏi của nhóm**, chọn ai trả lời: trưởng nhóm dẫn dắt, hoặc **Hỏi tôi**.',
          'Chọn các mục còn lại rồi nhấn **Bắt đầu nhóm**. Mother Claude tạo bản sao trước.',
        ],
        points: [
          'Bản sao là một bản clone git trên máy này, không có remote, nên không gì bị đẩy đi nhầm từ đó. Những gì git bỏ qua, như các gói phụ thuộc, không được sao chép, trừ các tệp mà `.worktreeinclude` nêu tên. Các quyền và ngân sách theo ngày bạn đã đặt cho dự án cũng áp dụng trong các bản sao của nó.',
          'Trên trang của nhóm, thẻ cho biết nhóm làm việc cho ai cũng cho biết nhóm phụ trách những gì, kho mã riêng của nhóm nằm ở đâu và ai trả lời nhóm. **Thay đổi** cho bạn đổi các mục đó ngay khi nhóm đang chạy.',
          'Khi bạn dừng hay gỡ một nhóm, hoặc hủy một tác vụ hay mục tiêu, trước hết bạn thấy nhóm khác đang chờ những gì. Khi nhóm dẫn dắt đã dừng, bạn trả lời thay cho trưởng nhóm đó. Khi nó bị gỡ, mỗi nhóm còn lại trở thành một nhóm độc lập.',
          'Gỡ một nhóm thì bản sao của nó vẫn ở nguyên chỗ cũ.',
        ],
      },
      {
        heading: 'Một nhóm trưởng nhóm đề nghị',
        intro:
          'Khi thấy một phần việc quá lớn với một vai trò, trưởng nhóm có thể đề nghị bạn thêm một nhóm để làm phần đó. Đề nghị không làm gì bắt đầu cả.',
        steps: [
          'Dòng của nó ở **Cần bạn** ghi **Nhóm được đề nghị**; nhấn **Bắt đầu hoặc từ chối**.',
          'Đọc nhóm sẽ làm phần nào, phụ trách những gì, và vì sao.',
          'Nhấn **Bắt đầu nhóm này…** để mở **Bắt đầu một nhóm** với các mục đó đã điền sẵn, hoặc viết lý do rồi nhấn **Từ chối**.',
        ],
        points: [
          'Trưởng nhóm không bao giờ đề nghị thư mục, máy tính, tài khoản, ngân sách hay một chế độ không cần hỏi quyền: bạn chọn những điều đó khi bắt đầu nhóm. Mỗi lúc có thể có tối đa ba đề nghị đang mở.',
        ],
      },
      {
        heading: 'Tạm dừng một nhóm',
        steps: [
          'Trên trang của nhóm, nhấn **Tạm dừng nhóm**.',
          'Nếu có vai trò đang làm việc, **Tạm dừng nhóm?** liệt kê từng vai trò và việc nó đang làm. Chọn **Tạm dừng sau mỗi bước**, hoặc **Tạm dừng ngay** để cắt ngang các bước của chúng.',
          'Để tiếp tục, nhấn **Tiếp tục** trên dải thông báo **… đã tạm dừng**.',
        ],
        points: [
          'Mỗi phiên do Mother Claude chạy tạm dừng ở một thời điểm an toàn, giữa hai bước; dải thông báo cho biết phiên nào vẫn đang hoàn tất bước của mình, và **Tạm dừng chúng ngay** cắt ngang chúng. Trong lúc đó không có gì của nhóm khởi chạy hay được giao, và tin nhắn gửi các vai trò của nhóm sẽ chờ.',
          'Một phiên được khởi chạy ở nơi khác, hoặc một vai trò trên máy tính khác, được báo dừng lại sau bước của nó.',
          '**Tiếp tục** cho các phiên mà lần tạm dừng đang giữ chạy tiếp, mỗi phiên được báo điều gì đã dừng, và những gì đã chờ sẽ đến với chúng. **Dừng nhóm** cũng kết thúc lần tạm dừng.',
        ],
      },
      {
        heading: 'Hoạt động và chi phí',
        intro:
          '**Hoạt động và chi phí**, trên trang của một nhóm bên dưới **Tác vụ định kỳ**, cho thấy những gì đã diễn ra trong nhóm và chi phí của từng mục tiêu. Nhấn **Hiển thị** để mở; mỗi thiết bị nhớ mục này đang mở hay không.',
        points: [
          '**Chi phí theo mục tiêu** liệt kê từng mục tiêu với số tác vụ đã hoàn thành trên số tác vụ đã kết thúc, chi phí ước tính của chúng và số lần nó cần đến bạn (**Cần đến bạn**), rồi đến công việc không thuộc mục tiêu nào; màn hình rộng có thêm token và chi phí trên mỗi tác vụ hoàn thành. Các lần xem xét của một mục tiêu được tính vào mục tiêu đó. Số tiền chỉ là ước tính: chúng không bao giờ dừng việc gì.',
          '**Những gì đã diễn ra** liệt kê, mới nhất trước, các thay đổi trên bảng tác vụ, ghi chú các vai trò viết trên tác vụ của mình, tin nhắn trong luồng trao đổi và những gì xảy ra với chính nhóm: khởi chạy và dừng, tạm dừng, thay đổi vai trò, các lần ghi bị từ chối, các lần chạy của cổng kiểm tra và của tác vụ định kỳ. Mỗi mục cho biết ai: bạn (từ ứng dụng máy tính hoặc một thiết bị), một vai trò, hoặc Mother Claude.',
          'Chọn **Tất cả**, **Tác vụ**, **Mục tiêu**, **Tin nhắn** hoặc **Nhóm**, và nhấn **Xem cũ hơn** để xem thêm. Một tác vụ hoặc mục tiêu chỉ cách một lần chạm.',
        ],
      },
      {
        heading: 'Dừng, tiếp tục hoặc gỡ bỏ nhóm',
        steps: [
          'Nhấn **Dừng nhóm** và xác nhận. Mọi phiên vai trò sẽ dừng; cuộc trò chuyện của chúng được giữ lại.',
          'Nhấn **Tiếp tục** để chạy lại nhóm.',
          'Để xóa một nhóm đã dừng, nhấn **Gỡ bỏ** và xác nhận. Bảng của nhóm vẫn ở lại với dự án.',
        ],
      },
      {
        heading: 'Mẫu',
        points: [
          'Thẻ **Mẫu quy trình** liệt kê các mẫu có sẵn theo mục đích sử dụng (**Phần mềm**, **Sản phẩm, ứng dụng & trò chơi**, **Tiếp thị & truyền thông**, **Viết & nội dung**, **Nghiên cứu & dữ liệu**, **Kinh doanh & vận hành**), sau đó là **Mẫu của bạn**, mỗi mẫu với các vai trò, mô hình của chúng và luồng công việc: kết quả của một vai trò được chuyển tiếp cho ai. **Bắt đầu…** mở **Bắt đầu một nhóm** với mẫu đó.',
          '**Xem** mở một mẫu có sẵn ở thẻ **Cách hoạt động**: hành trình của một mục tiêu qua nhóm, từng bước — ai làm gì, vai trò nào đang giữ công việc, điều gì khiến nó bị trả lại. Nó tự phát; **Tạm dừng**, các mũi tên và chấm của mỗi bước cho bạn đi qua theo nhịp của mình. Ở **Ví dụ** là các yêu cầu để bắt đầu, mỗi yêu cầu kèm những gì cần chuẩn bị và kết quả nhận được: **Sao chép** lấy yêu cầu, **Bắt đầu một nhóm với yêu cầu này** mở **Bắt đầu một nhóm** với yêu cầu đó.',
          '**Mẫu mới** để tự viết mẫu; mẫu có sẵn thì cố định, nên muốn đổi một mẫu, hãy nhấn **Xem** rồi **Nhân bản để sửa**.',
          'Mẫu của bạn có **Sửa**, **Nhân bản** và xóa. **Sửa** mở mẫu dưới dạng sơ đồ (**Trực quan**): kéo một vai trò để di chuyển, và kéo từ chấm ở cạnh phải của nó sang một vai trò khác để chuyển kết quả cho vai trò đó, sang **Xem xét** để thêm một bước mà vai trò đó xem xét, hoặc sang **Gộp** để chọn ai gộp kết quả. **Thêm vai trò** và **Tự sắp xếp** nằm phía trên sơ đồ.',
          'Để gộp hai mẫu thành một nhóm, nhấn **Thêm từ một mẫu…** bên cạnh **Thêm vai trò**, chọn mẫu kia và đánh dấu các vai trò của nó. Chúng mang theo chỉ dẫn, tệp và mô hình, các bước chuyển giao giữa chúng, cùng các thư mục, công cụ của ứng dụng khác và việc định kỳ mà chúng cần; bảng này nêu rõ những gì đi kèm và những gì không còn chỗ. Trưởng nhóm, các bước xem xét, các lần kiểm tra và người duyệt của bạn giữ nguyên. Trưởng nhóm của mẫu kia, nếu bạn đánh dấu, tham gia như một vai trò thường.',
          'Chọn một vai trò, một mũi tên, **Xem xét** hoặc **Gộp** để sửa trong bảng bên cạnh sơ đồ (bên dưới trên điện thoại); bảng này làm được mọi việc mà thao tác kéo làm. **JSON** hiện cùng mẫu đó dưới dạng văn bản; **Kiểm tra** đặt từng vấn đề lên vai trò hoặc mũi tên của nó và liệt kê ra, còn **Lưu** giữ lại mẫu.',
          'Khi không chọn gì, mục **Thư mục** của bảng bên cạnh nêu các thư mục ngoài dự án (**Thêm thư mục**); **Làm việc trong** và **Còn dùng** của một vai trò chọn thư mục của riêng nó. **Dùng để làm gì** chọn mục mà mẫu được liệt kê dưới đó.',
          'Với một ứng dụng của nhiều nhóm, **Các nhóm làm việc cho nhóm này** (**Thêm một nhóm**) nêu từng nhóm: phần việc của nó, mẫu để bắt đầu nó, và những gì nó phụ trách hoặc nơi đặt kho mã riêng của nó. Mỗi nhóm được bắt đầu từ trang của nhóm.',
          '**Loại** của một vai trò (không phải trưởng nhóm) cho các vai trò dùng chung tác vụ: vai trò rảnh đầu tiên của loại đó nhận từng tác vụ viết cho loại, và giữ nó. Khi không chọn gì, **Ai duyệt kế hoạch của mục tiêu** và **Ai đưa ra kết luận cuối cùng cho mục tiêu** cho biết nhóm tự quyết hay sẽ hỏi bạn.',
          '**Gộp** còn cho biết **Ai chạy cổng kiểm tra** (kèm **Giới hạn thời gian (phút)** khi Mother Claude chạy nó), liệt kê các **Kiểm tra** ngoài nó và, ở **Khi một mục tiêu được duyệt**, kết quả ở lại trên nhánh của nhóm, trưởng nhóm gộp nó, hay trưởng nhóm mở một pull request (**Nhánh đích**).',
          '**Xem xét theo từng bước**, trên **Gộp**, thêm các bước xem xét: một nút **Xem xét** giữa các vai trò và **Gộp**, với bảng liệt kê các bước theo thứ tự (**Thêm một bước**), mỗi bước có người xem xét (**Người xem xét**), **Điều cần xem xét**, có phải là **Chỉ bước xem xét cuối của một mục tiêu** hay không, **Tác vụ được xem xét** và **Chỉ khi các tệp này thay đổi**, cùng **Số vòng trước khi sang phiên mới**.',
          '**Xuất** lưu một mẫu, kể cả mẫu có sẵn, ra tệp: ứng dụng máy tính hỏi bạn lưu ở đâu, trình duyệt thì tải nó xuống.',
          '**Nhập…** đọc một tệp như thế và hiện toàn bộ mẫu trước khi lưu bất cứ gì: chỉ dẫn của từng vai trò, những gì nó được sửa, cách nó chạy, vai trò nào bắt đầu cùng nhóm, cổng kiểm tra, các lệnh kiểm tra và ai chạy chúng, cùng mọi vấn đề. Máy tính và tài khoản trong tệp được bỏ ra và liệt kê. Nhấn **Nhập**: mẫu trở thành một mẫu của bạn và mở ra để sửa. Không có gì bắt đầu cho đến khi bạn bắt đầu một nhóm từ nó.',
          '**Phiên bản cũ**, trên một mẫu của bạn, liệt kê các phiên bản mà những lần lưu đã thay thế, 20 bản gần nhất; mở một bản để đọc toàn bộ, và **Khôi phục…** lưu nó thành bản mới nhất.',
          'Một phiên có thể đề xuất một mẫu: hãy mô tả nhóm bạn cần cho bất kỳ phiên nào. Những gì nó soạn hiện ở **Do các phiên của bạn đề xuất**, kèm lý do; **Đọc toàn bộ** hiện nó như **Nhập…**, bỏ ra các máy tính và tài khoản, và **Lưu** biến nó thành một mẫu của bạn. **Bỏ qua** gỡ nó đi. Không có gì bắt đầu cho đến khi bạn bắt đầu một nhóm từ mẫu này.',
        ],
        links: [{ label: 'Mở Mẫu quy trình', path: '/teams/templates' }],
      },
    ],
  },
  'teams-apps': {
    id: 'teams-apps',
    title: 'Làm một ứng dụng với một hoặc nhiều nhóm',
    icon: 'monitor',
    group: 'teams',
    summary:
      'Cách tổ chức nào hợp với ứng dụng cho Mac và Windows, ứng dụng có các mô-đun lớn hay siêu ứng dụng, theo từng bước.',
    intro:
      'Ba mẫu có sẵn đưa một ứng dụng từ bản yêu cầu đến kết quả đã được kiểm tra và gộp: **Mac and Windows delivery**, **Several teams, one application** và **Module team**. Hãy chọn cách tổ chức hợp với ứng dụng của bạn, rồi làm theo các bước.',
    keywords: [
      'máy mac',
      'máy windows',
      'cả hai hệ điều hành',
      'đa nền tảng',
      'mô-đun',
      'ứng dụng nhỏ',
      'siêu ứng dụng',
      'nhiều nhóm',
      'bộ cài đặt',
      'người kiểm thử',
      'bàn giao',
      'từ đầu đến cuối',
    ],
    sections: [
      {
        heading: 'Chọn cách tổ chức',
        terms: [
          {
            term: 'Một nhóm, trên máy Mac và máy Windows',
            text: 'Ứng dụng phải chạy trên cả hai hệ điều hành, và một nhóm đủ sức làm: tới khoảng ba mô-đun, hoặc các mô-đun dùng chung phần lớn mã nguồn. Hãy bắt đầu **Mac and Windows delivery**.',
          },
          {
            term: 'Mỗi mô-đun một nhóm',
            text: 'Một kho mã có nhiều mô-đun, mỗi mô-đun có những tính năng riêng cần lập kế hoạch, xây dựng và kiểm thử cùng lúc. **Several teams, one application** dẫn dắt, và mỗi mô-đun có một **Module team**.',
          },
          {
            term: 'Mỗi ứng dụng nhỏ một nhóm',
            text: 'Một siêu ứng dụng mà mỗi ứng dụng nhỏ có kho mã riêng. Vẫn hai mẫu đó, mỗi nhóm làm trong kho mã của mình.',
          },
        ],
        tips: [
          'Chưa chắc? Hãy bắt đầu với một nhóm. Trưởng nhóm có thể đề nghị bạn thêm một nhóm khi một phần việc hóa ra quá lớn.',
        ],
        notes: [
          'Mỗi nhóm thêm vào là thêm một trưởng nhóm và một lần xem xét cuối, nên nhiều nhóm tốn kém hơn và chạm giới hạn của gói sớm hơn.',
        ],
      },
      {
        heading: 'Một nhóm, trên Mac và Windows',
        intro:
          'Hai lập trình viên và một người kiểm thử làm việc trên máy Mac, một lập trình viên và một người kiểm thử trên máy Windows. Mother Claude kiểm tra mọi tác vụ đã xong trên cả hai máy. Cuối cùng, người kiểm thử trên mỗi máy dùng thử toàn bộ ứng dụng trước khi bạn đưa ra kết luận.',
        steps: [
          'Đặt dự án trên cả hai máy tính, cùng những gì cần để xây dựng nó: với các ví dụ là Node.js.',
          'Ghép nối hai máy trong **Máy tính**. Trên máy Windows, cấp cho máy Mac quyền **Chạy**.',
          'Trên máy Mac, mở **Nhóm › Mẫu quy trình** và nhấn **Bắt đầu…** ở **Mac and Windows delivery**.',
          'Chọn dự án. Viết yêu cầu hoặc bắt đầu từ một ví dụ, và liệt kê những gì người dùng phải thấy hoạt động trên mỗi hệ điều hành: những người kiểm thử làm theo danh sách đó.',
          'Nhấn **Bắt đầu nhóm**. Đọc các lệnh, mỗi lệnh nằm cạnh máy tính mà nó chạy trên đó, rồi nhấn **Cho chạy lệnh và bắt đầu nhóm**.',
          'Duyệt kế hoạch khi trưởng nhóm đề nghị.',
          'Ở lần xem xét cuối của mục tiêu, đọc những gì đã được kiểm tra và dùng thử trên mỗi hệ điều hành, rồi đưa ra kết luận.',
        ],
        points: [
          'Những gì trượt trên một hệ điều hành quay về vai trò của nó, kèm kết quả in ra trên máy đó.',
          'Khi máy Windows đang tắt, các lệnh kiểm tra và các vai trò trên máy đó chờ. Bạn có thể tiếp tục mà không có các lệnh kiểm tra ấy, và mục tiêu sẽ ghi lại vĩnh viễn điều đó.',
          'Để nhận về các bộ cài đặt, nhấn **Thay đổi nhóm**, mở **Gộp**, và ở hai lệnh kiểm tra trên toàn bộ thay đổi, ghi tên chúng vào **Tệp cần mang về**, ví dụ `dist/*.dmg` và `dist/*.exe`.',
          'Các lệnh kiểm tra chạy `npm install-test`: cài những gì dự án cần rồi chạy các bài kiểm thử của nó. Với dự án không dùng npm, hãy đổi lệnh ở **Thay đổi thêm cho nhóm này…** khi bắt đầu nhóm.',
        ],
        links: [
          { label: 'Xem Ghép nối các máy tính của bạn', path: '/help/machines-pair' },
          {
            label: 'Xem Kiểm tra trên các máy tính khác của bạn',
            path: '/help/teams',
            fragment: 'checks-on-your-other-computers',
          },
        ],
      },
      {
        heading: 'Mỗi mô-đun một nhóm',
        steps: [
          'Bắt đầu **Several teams, one application** trên dự án. Nếu là dự án mới, nhấn **Dự án mới…** trước.',
          'Trong yêu cầu, cho biết ứng dụng làm gì, gồm những phần nào nếu bạn đã biết, và thế nào là xong. Ví dụ đầu tiên là một mẫu tham khảo.',
          'Duyệt kế hoạch. Trưởng nhóm cho viết và gộp trước những gì các mô-đun dùng chung.',
          'Khi trưởng nhóm đề nghị một nhóm, nhấn **Bắt đầu hoặc từ chối** trên dòng của nó ở **Cần bạn**. Đọc nhóm sẽ phụ trách những tệp nào, rồi nhấn **Bắt đầu nhóm này…**.',
          'Các mục đã được điền sẵn: một **Module team** trong một bản sao của dự án. Nhấn **Bắt đầu nhóm**. Làm tương tự cho từng mô-đun.',
          'Theo dõi các nhóm ở **Ứng dụng** trên trang của nhóm dẫn dắt, và cuối cùng đưa ra kết luận về toàn bộ.',
        ],
        points: [
          'Bạn duyệt kế hoạch của ứng dụng. Trưởng nhóm dẫn dắt duyệt kế hoạch của các nhóm mô-đun, xem xét những gì họ bàn giao và gộp lại.',
          'Để kiểm tra toàn bộ cả trên Windows, nhấn **Thay đổi nhóm** ở nhóm dẫn dắt, mở **Gộp**, và thêm một lệnh kiểm tra trên **một máy Windows bất kỳ**, chạy **Trên toàn bộ thay đổi của một mục tiêu, trước bước xem xét cuối**.',
          'Mọi nhóm dùng chung các chỗ của máy tính này: ba phiên vai trò cùng lúc, trừ khi bạn tăng **Giới hạn của bạn** trong **Nhóm › Công suất › Cài đặt**.',
        ],
        links: [
          {
            label: 'Xem Nhiều nhóm, một ứng dụng',
            path: '/help/teams',
            fragment: 'several-teams-one-application',
          },
          { label: 'Xem Công suất, định tuyến và ngân sách', path: '/help/capacity' },
        ],
      },
      {
        heading: 'Mỗi ứng dụng nhỏ một nhóm',
        steps: [
          'Chuẩn bị một kho mã cho phần khung, tức ứng dụng mở các ứng dụng nhỏ, và một kho mã cho mỗi ứng dụng nhỏ. **Dự án mới…** tạo một kho trống.',
          'Bắt đầu **Several teams, one application** trên phần khung. Ví dụ thứ hai là một bản yêu cầu tham khảo.',
          'Duyệt kế hoạch. Trưởng nhóm cho viết quy ước chung trước: mỗi ứng dụng nhỏ cung cấp những gì, và phần khung mở nó ra sao.',
          'Khi trưởng nhóm đề nghị một nhóm, nhấn **Bắt đầu hoặc từ chối**, rồi **Bắt đầu nhóm này…**. Chọn **Trong thư mục tôi chọn: một kho mã riêng**, rồi chọn thư mục của ứng dụng nhỏ đó.',
          'Ở **Vị trí của nhóm trong toàn bộ ứng dụng**, ghi chỗ của nó trong phần khung, ví dụ `apps/pay`.',
          'Nhấn **Bắt đầu nhóm**, và làm tương tự cho từng ứng dụng nhỏ.',
        ],
        points: [
          'Để kiểm tra toàn bộ, Mother Claude đặt phiên bản đã được chấp nhận của mỗi ứng dụng nhỏ vào đúng chỗ, trong một thư mục riêng của nó. Các kho mã của bạn vẫn nguyên như cũ.',
          'Mỗi ứng dụng nhỏ được hoàn tất trong kho mã của mình, sau khi trưởng nhóm dẫn dắt đã duyệt kết quả ở đó.',
        ],
        links: [
          {
            label: 'Xem Kiểm tra chung các ứng dụng nhỏ có kho mã riêng',
            path: '/help/teams',
            fragment: 'check-mini-apps-with-repositories-of-their-own-together',
          },
        ],
      },
      {
        heading: 'Cần những gì',
        points: [
          '**Phần của bạn**: bạn bắt đầu từng nhóm, xác nhận các lệnh mà mỗi máy tính được chạy, duyệt kế hoạch của ứng dụng và đưa ra kết luận cuối. **Cần bạn** cho biết khi có việc khác chờ bạn.',
          '**Chỗ trên ổ đĩa**: mỗi bản sao của dự án, và worktree của mỗi vai trò, tự cài các gói phụ thuộc của mình. **Bắt đầu một nhóm** cho biết một bản sao chiếm bao nhiêu.',
          '**Chi phí**: **Hoạt động và chi phí** trên trang của một nhóm cho biết mỗi mục tiêu tốn bao nhiêu, và **Ứng dụng** cho biết mọi nhóm của ứng dụng đã làm gì.',
          '**Phát hành**: Mother Claude không bao giờ ký, phát hành hay tải lên thứ gì của bạn. Trưởng nhóm được dặn phải hỏi bạn trước.',
        ],
      },
    ],
  },
  capacity: {
    id: 'capacity',
    title: 'Công suất, định tuyến và ngân sách',
    icon: 'gauge',
    group: 'teams',
    summary:
      'Vì sao một phiên vai trò phải chờ, giới hạn của bạn, ngân sách, cách chọn mô hình và chi phí.',
    intro:
      '**Công suất**, một thẻ của **Nhóm**, cho biết có bao nhiêu phiên vai trò đang chạy và vì sao các phiên khác phải chờ, kèm bộ nhớ và mức dùng gói của từng tài khoản, trong năm mục: **Hiện tại**, **Ngân sách**, **Mô hình**, **Chi phí** và **Cài đặt**. Các con số tiền chỉ là ước tính.',
    keywords: [
      'giới hạn',
      'ngân sách',
      'chi phí',
      'định tuyến',
      'mô hình',
      'bộ phân loại',
      'báo cáo',
      'đang chờ',
      'bộ nhớ',
      'tiền',
    ],
    sections: [
      {
        heading: 'Vì sao một phiên vai trò phải chờ',
        intro:
          'Mục **Hiện tại** cho thấy các phiên vai trò đang chạy và đang chờ, mỗi phiên kèm lý do bằng lời dễ hiểu. Một vai trò phải chờ khi:',
        points: [
          'Đã chạm giới hạn số phiên vai trò của bạn (không tính trưởng nhóm), hoặc của dự án.',
          'Không đủ bộ nhớ trống.',
          'Khung 5 giờ của tài khoản gần cạn: từ 85 % chỉ trưởng nhóm được bắt đầu, từ 95 % thì không phiên nào.',
          'Claude đã từ chối một yêu cầu vì giới hạn tần suất: việc khởi chạy phải chờ đến lúc giới hạn được đặt lại.',
          'Ngân sách theo ngày của dự án đã dùng hết.',
          'Một nhóm khác được đi trước: các nhóm dùng chung chỗ ở đây, và nhóm đang chạy ít phiên vai trò nhất sẽ bắt đầu trước.',
        ],
        tips: [
          'Một phiên vai trò không có việc sẽ nhường chỗ cho nhóm đang chờ, và một trưởng nhóm đang chờ người khác sẽ nghỉ đến lượt mình. Cả hai đều giữ nguyên cuộc trò chuyện.',
          'Vai trò chờ quá 10 phút sẽ gửi thông báo đẩy.',
          'Các giới hạn tốc độ mà Claude đã báo, và gói của mỗi tài khoản còn lại bao nhiêu, cũng có trên **Tài khoản › Mức dùng**.',
        ],
        links: [
          { label: 'Mở Công suất', path: '/teams/capacity' },
          { label: 'Mở Mức dùng', path: '/accounts/usage' },
        ],
      },
      {
        heading: 'Đặt giới hạn',
        steps: [
          'Mở **Nhóm › Công suất › Cài đặt** và nhấn **Sửa**.',
          'Đặt **Giới hạn của bạn** và **Giới hạn mỗi dự án** (từ 1 đến 16).',
          'Cho riêng một thư mục, nhấn **Thêm dự án** ở **Giới hạn riêng cho dự án**.',
          'Nhấn **Lưu**.',
        ],
        points: [
          'Mặc định là tổng cộng 3 phiên vai trò và 4 phiên mỗi dự án, luôn chừa trống 2 GB bộ nhớ. Ngưỡng bộ nhớ và ngưỡng mức dùng gói cũng nằm ở đó.',
          'Ở **Những gì vẫn cần bạn**, **Nhắc tôi một lần** cho biết khi nào một điều mà nhóm chờ ở bạn được gửi thông báo thêm một lần: **Sau một giờ** trừ khi bạn đổi, hoặc **Không bao giờ**. Lựa chọn được lưu ngay.',
        ],
      },
      {
        heading: 'Ngân sách',
        steps: [
          'Mở **Nhóm › Công suất › Ngân sách** và nhấn **Sửa ngân sách**.',
          'Đặt **Mỗi dự án, theo ngày (USD)**, **Một phiên vai trò (USD)** và **Một tác vụ (USD)**. Để trống nghĩa là không có ngân sách.',
          'Đặt **Cảnh báo ở mức (%)** và cách nhận cảnh báo.',
          'Nhấn **Lưu ngân sách**.',
        ],
        points: [
          'Khi ngân sách theo ngày của một dự án đã hết, không phiên làm việc mới nào được bắt đầu ở đó cho đến ngày mai (trưởng nhóm thì vẫn được). Từ mức cảnh báo trở đi, việc lẽ ra dùng Opus ở dự án đó sẽ chạy bằng Sonnet.',
          'Ngân sách cho một phiên vai trò chỉ được áp dụng với tài khoản trả tiền theo token; với tài khoản dùng gói, nó chỉ được hiển thị chứ không áp dụng.',
        ],
      },
      {
        heading: 'Cách chọn mô hình',
        where: 'desktop',
        intro:
          'Mỗi loại tác vụ có mô hình và mức nỗ lực riêng: lập kế hoạch, kiến trúc và rà soát dùng Opus; viết mã, kiểm thử và sửa lỗi dùng Sonnet; tìm kiếm và tóm tắt dùng Haiku. Tác vụ liên tục không qua được kiểm tra sẽ được nâng lên một bậc.',
        steps: [
          'Mở **Nhóm › Công suất › Mô hình** và nhấn **Sửa chính sách**.',
          'Đổi **Loại tác vụ**, **Thang nâng bậc**, **Chốt ngân sách** hoặc **Mô hình dự phòng**.',
          'Nhấn **Lưu chính sách**.',
        ],
        points: [
          'Điều bạn chọn cho một vai trò đứng trước, khi bạn bắt đầu hoặc thay đổi một nhóm. Chính sách này chọn phần còn lại, và mô hình cùng mức nỗ lực mà mẫu nêu chỉ được dùng cho loại tác vụ mà chính sách không nói gì.',
          'Mỗi mô hình được chọn trong những mô hình Claude Code liệt kê. **Luôn là bản mới nhất** đi theo các bản phát hành mới; một mô hình chọn theo id thì giữ nguyên là mô hình đó.',
          '**Đặt lại mặc định** đưa chính sách về như ban đầu.',
          'Điện thoại chỉ xem được chính sách; việc sửa làm trong ứng dụng máy tính.',
        ],
      },
      {
        heading: 'Bộ phân loại tác vụ',
        where: 'desktop',
        points: [
          'Ở **Bộ phân loại tác vụ**, **Phân loại bằng Claude Haiku (tốn token)** dùng một mô hình để phân loại tác vụ thay vì dựa vào từ khóa. Tùy chọn này mặc định tắt và cần một khóa API Anthropic.',
          '**Cách tài khoản trả phí** cho biết mỗi tài khoản dùng gói hay trả tiền theo token.',
        ],
      },
      {
        heading: 'Chi phí',
        points: [
          'Mục **Chi phí** hiện chi phí và kết quả của các tác vụ trong **7 ngày**, **30 ngày** hoặc **90 ngày**. **CSV** và **Mọi tác vụ** để tải chúng về.',
          'Với tài khoản dùng gói, chi phí là số tiền mà API lẽ ra sẽ tính.',
          '**Được chấp nhận ngay lần duyệt đầu** cho biết bao nhiêu phần công việc được xem xét đã qua ngay lần duyệt đầu, và cột **Lần duyệt đầu** cho biết điều đó theo từng loại tác vụ, mô hình và mức nỗ lực.',
        ],
      },
      {
        heading: 'Trên điện thoại',
        points: [
          'Điện thoại xem được mọi thứ ở đây và có thể đổi giới hạn và ngân sách.',
          'Chính sách định tuyến, cách tài khoản thanh toán và bộ phân loại thì đổi trong ứng dụng máy tính.',
        ],
      },
    ],
  },

  // ───────────── Claude Code tools and the HTTP API (Settings and connections)
  'claude-code-tools': {
    id: 'claude-code-tools',
    title: 'Công cụ Claude Code',
    icon: 'zap',
    group: 'settings',
    summary:
      'Công cụ riêng của Mother Claude cho các phiên của bạn: trình duyệt, bảng tác vụ và nhiều thứ khác.',
    intro:
      'Mother Claude cấp cho mọi phiên Claude Code trên máy tính của bạn các công cụ riêng: trình duyệt, trang web công khai không cần trình duyệt của bạn (`page_read`), bảng tác vụ của nhóm, các nhóm, các máy tính khác của bạn (`machine_run` và các công cụ đi kèm), các phiên khác của bạn (`session_ask` và các công cụ đi kèm), và chính Mother Claude. Phiên thấy chúng dưới tên `mcp__plugin_mother-claude_mc__<tool>`.',
    keywords: ['công cụ', 'máy chủ MCP', 'dịch vụ', 'bật công cụ', 'tắt công cụ'],
    sections: [
      {
        heading: 'Bật hoặc tắt',
        where: 'desktop',
        steps: [
          'Mở **Cài đặt** và, ở **Claude Code**, chọn **Công cụ cho Claude Code**.',
          'Ở **Công cụ cho Claude Code (MCP)**, bật hoặc tắt **Cấp công cụ của Mother Claude cho các phiên**.',
        ],
        points: [
          'Mặc định chúng được bật. Phiên bắt đầu từ lúc đó trở đi sẽ có chúng; phiên đang chạy thì có sau `/reload-plugins` hoặc khi khởi động lại.',
          'Khi tắt: phiên không có công cụ, và lệnh gọi từ các phiên đang chạy bị từ chối.',
        ],
        links: [{ label: 'Mở Công cụ cho Claude Code', path: '/settings/tools' }],
      },
      {
        heading: 'Phiên nào có công cụ',
        points: [
          'Phiên do Mother Claude khởi chạy tự có công cụ.',
          'Phiên trong terminal, VS Code và JetBrains có công cụ qua plugin Mother Claude: hãy cài plugin đó trong **Phiên bắt đầu ở nơi khác**.',
          'Cuộc trò chuyện bắt đầu qua HTTP API hiện chưa có công cụ.',
          'Trang này hiện số **Công cụ**, **Phiên đã kết nối (15 phút qua)**, việc **Phiên do Mother Claude khởi chạy** có công cụ hay không, plugin, và **Lệnh gọi gần đây**.',
          'Khi plugin chưa được cài, hoặc cũ hơn ứng dụng này, một dòng sẽ báo điều đó, kèm liên kết tới **Phiên bắt đầu ở nơi khác**.',
        ],
        links: [{ label: 'Mở Phiên bắt đầu ở nơi khác', path: '/elsewhere' }],
      },
      {
        heading: 'Yêu cầu duyệt',
        points: [
          'Ở chế độ quyền mặc định, Claude Code hỏi trước khi dùng một trong các công cụ này. Phiên do Mother Claude chạy hỏi bằng một thẻ yêu cầu duyệt; phiên bắt đầu ở nơi khác hỏi trong cửa sổ của chính nó.',
          'Mọi việc nguy hiểm mà một công cụ định làm đều trở thành thẻ yêu cầu duyệt trước.',
        ],
      },
      {
        heading: 'Những gì Claude Code chạy ngoài các phiên',
        intro:
          'Ngoài các phiên, Claude Code còn chạy một dịch vụ nền, các máy chủ MCP và công việc nền. **Máy tính › Máy Mac này › Chi tiết** (**Máy PC này** trên Windows) hiện những thứ đó, và liên kết ở cuối **Cài đặt › Công cụ cho Claude Code** dẫn tới đó.',
        terms: [
          {
            term: 'Dịch vụ nền của Claude Code',
            text: 'Daemon của nó: có kết nối được hay không, và trạng thái của nó.',
          },
          { term: 'Máy chủ MCP', text: 'Các máy chủ MCP đã cấu hình cho Claude Code, theo tên.' },
          { term: 'Công việc nền', text: 'Các công việc chạy bằng `claude --bg`.' },
        ],
        points: ['**Kiểm tra lại** sẽ đọc lại tất cả.'],
      },
    ],
  },
  skills: {
    id: 'skills',
    title: 'Kỹ năng',
    icon: 'book',
    group: 'settings',
    summary:
      'Dạy Claude làm một việc theo cách của bạn: trong một phiên, trong một dự án hoặc trong mọi phiên.',
    intro:
      'Kỹ năng là một bản hướng dẫn ngắn mà Claude đọc khi phù hợp, hoặc khi bạn gọi tên nó: cách bạn viết ghi chú phát hành, cách điền một biểu mẫu PDF. **Kỹ năng** cho xem các kỹ năng trên máy tính này và thêm kỹ năng mới: vào một phiên để thử, vào một dự án, hoặc cho mọi nơi.',
    keywords: [
      'kỹ năng',
      'thêm kỹ năng',
      'kỹ năng cho mọi phiên',
      'kỹ năng của phiên',
      'kỹ năng của dự án',
      'đưa ra mọi nơi',
      'hướng dẫn cho Claude',
    ],
    sections: [
      {
        heading: 'Thêm một kỹ năng',
        steps: [
          'Mở **Kỹ năng** (trong thanh bên của ứng dụng máy tính, hoặc trong **Thêm** trên điện thoại) và nhấn **Thêm kỹ năng**. Để thêm cho một phiên, mở phiên đó và nhấn **Thêm kỹ năng…** ở thẻ **Thông tin**.',
          'Chọn nguồn: **Thư mục hoặc tệp** (thư mục có `SKILL.md` bên trong, tệp `.zip` hoặc `.skill`), **GitHub** (địa chỉ của một kho công khai hoặc của một thư mục trong kho), hoặc **Tự viết**.',
          'Xem kỹ năng đó. Mother Claude hiện toàn bộ văn bản và mọi tệp, và cho biết khi một kỹ năng tự chạy lệnh, dùng công cụ mà không hỏi bạn, hoặc mang theo chương trình.',
          'Chọn nơi nó hoạt động rồi nhấn **Thêm**.',
        ],
        points: [
          'Một kho hoặc một thư mục có nhiều kỹ năng sẽ đưa ra từng kỹ năng để bạn chọn.',
          'Kỹ năng bảo Claude phải làm gì và có thể mang theo chương trình: chỉ thêm kỹ năng bạn tin cậy. Việc thêm và thay đổi kỹ năng làm được trên chính máy tính, hoặc từ thiết bị được phép làm các thao tác nguy hiểm.',
        ],
        links: [{ label: 'Mở Kỹ năng', path: '/skills' }],
      },
      {
        heading: 'Kỹ năng hoạt động ở đâu',
        points: [
          '**Chỉ phiên này**: phiên giữ kỹ năng khi bạn tiếp tục, khởi động lại, đổi tài khoản hoặc rẽ nhánh nó ở đây. Bạn gọi nó bằng `/session:` và tên của nó. Trong lúc phiên đang làm việc, phiên nhận kỹ năng đầu tiên khi làm xong.',
          '**Dự án này**: mọi phiên trong thư mục của dự án. Kỹ năng được lưu trong dự án, ở `.claude/skills`, nên ai làm việc với dự án cũng có nó sau khi bạn commit.',
          '**Mọi nơi**: mọi phiên trên máy tính này, kể cả các phiên trong terminal hoặc trình soạn thảo. Khi có nhiều tài khoản Claude, mỗi tài khoản giữ kỹ năng riêng.',
          'Phiên chạy trong terminal hoặc trình soạn thảo không nhận được kỹ năng cho riêng nó. Hãy thêm vào dự án của phiên, hoặc tiếp tục phiên ở đây trước.',
        ],
      },
      {
        heading: 'Từ một phiên ra mọi nơi, và ngược lại',
        steps: [
          'Mở kỹ năng, ở thẻ **Thông tin** của phiên hoặc ở **Kỹ năng**.',
          'Nhấn **Dùng ở nơi khác…** và chọn dự án hoặc mọi nơi.',
          'Nhấn **Chuyển sang đó**. Đánh dấu **Vẫn giữ nó ở chỗ hiện tại** nếu bạn muốn sao chép.',
        ],
        points: [
          'Cũng theo cách đó, bạn đưa một kỹ năng từ mọi nơi về một dự án hoặc một phiên.',
          '**Sao chép sang máy khác…** đặt nó lên một máy đã ghép nối, cho mọi phiên ở đó. Máy ấy phải cho phép máy này làm các thao tác nguy hiểm.',
        ],
      },
      {
        heading: 'Sửa, gỡ bỏ và hoàn tác',
        points: [
          '**Sửa** thay đổi văn bản của kỹ năng, **Gỡ bỏ…** bỏ nó đi.',
          'Mỗi thay đổi có thể hoàn tác trong một tuần, ở **Thay đổi gần đây** trong **Kỹ năng**. Việc hoàn tác không bao giờ ghi đè lên những gì bạn đã sửa sau đó.',
          'Kỹ năng có dấu **Liên kết** nằm ở một thư mục khác: hãy sửa ở đó. Ở đây bạn có thể sao chép nó hoặc gỡ liên kết.',
          'Kỹ năng từ claude.ai được thêm và gỡ trên claude.ai; kỹ năng của một plugin đến và đi cùng plugin đó.',
        ],
      },
      {
        heading: 'Một phiên không dùng kỹ năng mới',
        points: [
          'Các phiên do Mother Claude chạy đọc lại kỹ năng sau mỗi thay đổi. Trong terminal, Claude Code tự nhận ra; nếu không, hãy gõ `/reload-skills` ở đó.',
          'Claude dựa vào phần mô tả của kỹ năng để biết khi nào nó phù hợp. Hãy nói ở đó kỹ năng dùng để làm gì và khi nào nên dùng, hoặc gọi thẳng tên nó.',
        ],
      },
    ],
  },
  plugins: {
    id: 'plugins',
    title: 'Plugin',
    icon: 'puzzle',
    group: 'settings',
    summary:
      'Thêm plugin, trình kết nối và tiện ích máy tính cho Claude Code, cho mọi phiên hoặc cho một dự án, và tải lại chúng mà không cần khởi động lại.',
    intro:
      'Một **plugin** thêm kỹ năng, lệnh gạch chéo, tác tử, hook hoặc máy chủ MCP cho Claude Code. Một **trình kết nối** là một dịch vụ trên internet, như Notion hoặc Slack. Một **tiện ích máy tính** là chương trình làm cho ứng dụng Claude, như của Blender. **Plugin** tìm cả ba trong một lần tìm và thêm hoặc gỡ chúng, thông qua chính Claude Code; plugin và tiện ích còn có thể tắt và cập nhật.',
    keywords: [
      'cài plugin',
      'gỡ plugin',
      'tải lại plugin',
      'chợ plugin',
      'kết nối lại máy chủ MCP',
      'máy chủ MCP lỗi',
      'tiện ích mở rộng',
      'tiện ích máy tính',
      'trình kết nối',
      'danh mục của Claude',
    ],
    sections: [
      {
        heading: 'Cài một plugin',
        where: 'desktop',
        steps: [
          'Mở **Plugin** trong thanh bên.',
          'Ở **Tìm plugin**, tìm theo tên hoặc theo việc nó làm.',
          'Nhấn **Cài…** và chọn nơi bật nó: **Mọi nơi**, **Một dự án, cho mọi người** hoặc **Một dự án, chỉ bạn**, cùng với dự án.',
          'Nhấn **Cài đặt**.',
        ],
        points: [
          '**Mọi nơi** là mọi phiên bạn khởi chạy. **Một dự án, cho mọi người** được lưu trong `.claude/settings.json` của dự án, nên ai làm việc với dự án đó cũng có nó; **Một dự án, chỉ bạn** được lưu trong `.claude/settings.local.json` của dự án.',
          'Một số chợ plugin cài plugin bằng cách chạy một lệnh. Mother Claude hiện lệnh đó trước và chỉ chạy khi bạn nhấn **Chạy lệnh và cài**.',
          'Một plugin có thể chạy lệnh trên máy tính của bạn (qua hook và máy chủ MCP của nó): chỉ cài plugin từ những chợ plugin bạn tin cậy.',
        ],
        links: [{ label: 'Mở Plugin', path: '/plugins' }],
      },
      {
        heading: 'Thêm một trình kết nối',
        where: 'desktop',
        intro:
          'Trình kết nối cho Claude Code dùng một dịch vụ trên internet bằng tài khoản của bạn ở đó.',
        steps: [
          'Ở **Tìm plugin**, tìm dịch vụ đó. **Trình kết nối** chỉ hiện loại này.',
          'Nhấn **Thêm…**. Một số dịch vụ hỏi địa chỉ nào là của bạn, hoặc một ứng dụng khách OAuth; cửa sổ có liên kết tới nơi tìm nó.',
          'Chọn nơi bật nó và nhấn **Thêm**.',
          'Nhấn **Đăng nhập**. Trang của dịch vụ mở trong trình duyệt của bạn; hãy đăng nhập ở đó rồi quay lại.',
        ],
        points: [
          'Những gì Claude gửi cho một trình kết nối sẽ rời khỏi máy tính này: chỉ thêm những dịch vụ bạn tin cậy.',
          'Ở **Đã cài**, **Kiểm tra** hỏi xem trình kết nối có trả lời không, **Đăng nhập…** đăng nhập lại và **Gỡ bỏ…** bỏ nó đi, cùng thông tin đăng nhập.',
          'Một số chỉ dành cho các ứng dụng Claude. Hãy nhấn **Mở trên claude.ai** và kết nối ở đó: Claude Code tự dùng các trình kết nối của tài khoản Claude của bạn.',
        ],
      },
      {
        heading: 'Thêm một tiện ích máy tính',
        where: 'desktop',
        intro:
          'Tiện ích máy tính được làm cho ứng dụng Claude, và chỉ ứng dụng đó lấy được tệp của chúng từ Anthropic. Mother Claude giúp Claude Code cũng dùng được chúng khi có các tệp đó.',
        steps: [
          'Ở **Tìm plugin**, tìm nó (**Tiện ích máy tính** chỉ hiện loại này) và nhấn **Thêm…**.',
          'Chọn nơi lấy tệp của nó: **Qua ứng dụng Claude** (cài nó ở đó; sau đó cửa sổ tự tìm thấy), **Từ nhà phát triển, trên GitHub**, hoặc **Từ một tệp** kết thúc bằng `.mcpb`.',
          'Đọc xem nó chạy gì, cần gì và có những công cụ nào, rồi điền các cài đặt.',
          'Chọn nơi bật nó và nhấn **Thêm**.',
        ],
        points: [
          'Tiện ích là một chương trình có thể làm trên máy tính của bạn mọi việc bạn làm được. Chỉ thêm tiện ích của những nhà phát triển bạn tin cậy.',
          'Khi nó cần một chương trình mà máy tính này chưa có, như Node.js hoặc uv, cửa sổ sẽ cho biết và có liên kết tới chương trình đó. Hãy cài nó, rồi nhấn **Kiểm tra lại**.',
          'Một số còn cần thứ gì đó trong ứng dụng kia: ví dụ tiện ích của Blender cần add-on của nó trong Blender. Phần mô tả sẽ nói rõ.',
          'Khóa và mật khẩu do Claude Code giữ. **Cài đặt…** ở **Đã cài** thay đổi chúng; để trống một ô thì giá trị đã lưu được giữ nguyên. Để xóa một giá trị, hãy gỡ tiện ích rồi thêm lại.',
          '**Cập nhật…** hiện ra khi danh mục của Anthropic có phiên bản mới hơn.',
        ],
      },
      {
        heading: 'Thay đổi hoặc gỡ một plugin',
        where: 'desktop',
        points: [
          '**Đã cài** liệt kê từng plugin cùng nơi nó được bật, phiên bản và các máy chủ MCP nó mang theo. **Xem một dự án** thêm các plugin riêng của dự án đó.',
          '**Tắt** giữ plugin đã cài nhưng không dùng; **Cập nhật** lấy phiên bản mới nhất; **Gỡ bỏ…** gỡ cài đặt nó.',
          'Plugin từ claude.ai hoặc do tổ chức của bạn đặt thì được thay đổi ở nơi chúng đến.',
          'Plugin riêng của Mother Claude được bật và tắt trong **Phiên bắt đầu ở nơi khác**.',
        ],
      },
      {
        heading: 'Chợ plugin',
        where: 'desktop',
        points: [
          'Chợ plugin là nơi plugin đến từ đó. Thêm một chợ ở **Chợ plugin** bằng một kho GitHub (`owner/repo`), một địa chỉ git (`https://…`) hoặc đường dẫn đầy đủ của một thư mục trên máy tính này.',
          'Sau đó các plugin của nó hiện ở **Tìm plugin**. **Gỡ bỏ…** bỏ một chợ plugin.',
        ],
      },
      {
        heading: 'Nạp thay đổi vào các phiên đang chạy',
        points: [
          'Claude Code nạp plugin khi một phiên bắt đầu. Sau một thay đổi, **Tải lại trong các phiên đang chạy** khiến các phiên do Mother Claude chạy đọc lại plugin; phiên đang làm việc được để yên cho tới khi xong.',
          'Phiên bắt đầu ở nơi khác nạp chúng khi bạn gõ `/reload-plugins` trong phiên đó.',
          'Khi việc tải lại sẽ thay đổi công cụ của một phiên, tin nhắn tiếp theo của phiên đó sẽ đọc lại toàn bộ cuộc trò chuyện, tốn hơn: Mother Claude để nguyên phiên đó cho tới khi bạn nhấn **Vẫn tải lại chúng**.',
          'Trình kết nối bạn đã gỡ vẫn còn trong phiên đang chạy cho tới khi phiên đó khởi động lại.',
        ],
      },
      {
        heading: 'Một máy chủ MCP bị lỗi',
        intro:
          'Một máy chủ MCP làm việc với ứng dụng khác, chẳng hạn một plugin Figma, sẽ lỗi nếu ứng dụng đó chưa chạy lúc phiên bắt đầu.',
        steps: [
          'Mở ứng dụng kia (ví dụ, mở plugin trong Figma).',
          'Mở phiên và thẻ **Thông tin** của nó.',
          'Ở **Máy chủ MCP**, nhấn **Kết nối lại** bên cạnh máy chủ đó.',
        ],
        points: [
          'Máy chủ kết nối mà không cần khởi động lại phiên. **Tắt** và **Bật** chuyển một máy chủ chỉ cho phiên này.',
          '**Tải lại plugin** trên cùng thẻ đó đọc lại plugin của phiên, và **Thêm thư mục plugin cho phiên này…** nạp một plugin của bạn chỉ cho riêng phiên này.',
          'Trong phiên bắt đầu ở nơi khác, hãy gõ `/mcp` trong phiên đó để kết nối lại một máy chủ.',
        ],
      },
    ],
  },
  api: {
    id: 'api',
    title: 'HTTP API',
    icon: 'code',
    group: 'settings',
    summary: 'Điều khiển Claude trên máy tính này từ script và công cụ, qua HTTP.',
    intro:
      'Mother Claude có thể chạy một HTTP API cục bộ để điều khiển Claude trên máy tính này bằng tài khoản của bạn: cuộc trò chuyện, lượt, sự kiện trực tiếp và yêu cầu duyệt công cụ. Cuộc trò chuyện bắt đầu qua API là một phiên bình thường trên bảng điều khiển, và yêu cầu duyệt của nó hiện dưới dạng thẻ.',
    keywords: ['cầu nối', 'tập lệnh', 'cổng', 'máy chủ API', 'tự động hóa', 'lập trình'],
    sections: [
      {
        heading: 'Khởi động API',
        steps: [
          'Mở **HTTP API**.',
          'Ở **Mặc định**, điền **Thư mục làm việc** (để trống là thư mục chính của bạn).',
          'Chọn **Mô hình**, **Mức nỗ lực**, **Suy nghĩ** và **Quyền**, hoặc để **Mặc định** để dùng cài đặt Claude của riêng bạn.',
          'Ở **Cuộc trò chuyện**, dùng **Tin nhắn gửi vào** để chọn cuộc trò chuyện nhận tin nhắn.',
          'Nhấn **Khởi động API**.',
        ],
        points: [
          'Không có gì lắng nghe cho đến khi bạn khởi động API, trừ khi bạn chọn **Khởi chạy khi Mother Claude mở**.',
          'Những gì bạn chọn ở đây chỉ là mặc định: mỗi yêu cầu đều có thể ghi đè.',
          'Để áp dụng thay đổi về sau, nhấn **Khởi động lại với cài đặt này**. **Đổi cuộc trò chuyện** chỉ đổi cuộc trò chuyện.',
          '**Dừng** sẽ đóng cổng; các cuộc trò chuyện đang chạy vẫn tiếp tục.',
        ],
        links: [{ label: 'Mở HTTP API', path: '/http-api' }],
      },
      {
        heading: 'Dùng thử',
        points: [
          'Khi API đang chạy, **Tài liệu API** mở trang tham chiếu tương tác, còn **Console** mở một trang để bạn trò chuyện, xem luồng sự kiện và cho phép các lệnh gọi công cụ.',
          'Màn hình hiện sẵn một lệnh `curl` theo cài đặt của bạn.',
          'Các liên kết này chỉ dùng được trên chính máy tính đó.',
        ],
      },
      {
        heading: 'Token',
        points: [
          'Chương trình chạy trên máy tính này không cần token.',
          'Yêu cầu đến qua đường hầm cần token, và khi có đường hầm trỏ vào cổng API thì mọi yêu cầu đều cần.',
          'Máy chủ có khóa cần khóa đó trong mọi yêu cầu, kể cả từ máy tính này.',
          'Dòng **Xác thực** trên trang **HTTP API** cho biết lúc này cần gì.',
        ],
      },
      {
        heading: 'Mở cho đường hầm',
        where: 'desktop',
        points: [
          'Ở **Truy cập**, **Mở cho đường hầm** nhận lệnh gọi không cần token từ bất kỳ ai truy cập được cổng, kể cả qua đường hầm. Khởi động lại API để áp dụng.',
          'Khi đó, bất kỳ ai có địa chỉ đường hầm đều có thể bắt đầu cuộc trò chuyện và cho phép các lệnh gọi công cụ thông thường. Hãy để tắt nếu không cần; tùy chọn này tự tắt lại sau mỗi lần khởi động lại ứng dụng.',
        ],
      },
      {
        heading: 'Nhiều máy chủ API',
        intro:
          'Mỗi máy chủ API có cổng, phạm vi truy cập, khóa, tài khoản và các mặc định riêng: chẳng hạn một máy chủ chỉ cho máy tính này, một cho mạng cục bộ của bạn và một cho mọi nơi, qua ngrok.',
        steps: [
          'Nhấn **Thêm máy chủ API** ở đầu trang **HTTP API**.',
          'Điền **Tên** và, nếu có nhiều tài khoản, chọn **Tài khoản**.',
          'Để trống **Cổng** để dùng cổng trống kế tiếp.',
          'Nhấn **Thêm máy chủ API**.',
          'Ở **Truy cập**, chọn nơi nó **Truy cập được từ** và, nếu vượt ra ngoài máy tính này, đặt cho nó một **Khóa API**.',
          'Kiểm tra các mặc định còn lại của máy chủ, rồi khởi động nó, hoặc nhấn **Lưu mà không khởi động**.',
        ],
        points: [
          'Máy chủ mới chỉ truy cập được từ máy tính này cho tới khi bạn đổi.',
          'Danh sách hiện cổng của từng máy chủ, nơi truy cập được nó và nó có khóa hay không, và cho biết ai có thể dùng một máy chủ mà không cần khóa của nó.',
          '**Chỉ tài khoản này** khiến máy chủ chỉ chạy bằng một tài khoản: qua máy chủ đó, cuộc trò chuyện của các tài khoản khác coi như không tồn tại.',
          '**Quản lý** để đổi tên máy chủ, đổi cổng hoặc gỡ bỏ nó. Gỡ bỏ sẽ dừng máy chủ; các cuộc trò chuyện của nó vẫn được giữ.',
        ],
      },
    ],
  },

  'claude-api': {
    id: 'claude-api',
    title: 'Claude API',
    icon: 'code',
    group: 'settings',
    summary:
      'Dùng Postman, các SDK của Anthropic hoặc bất kỳ máy khách nào của Claude API với Mother Claude: chỉ cần đổi base URL.',
    intro:
      'Mỗi máy chủ HTTP API cũng nói Claude API — `POST /v1/messages`, `count_tokens` và `models` — với cùng yêu cầu, câu trả lời, luồng sự kiện và lỗi như của Anthropic. Claude Code trên máy tính này trả lời, đăng nhập bằng tài khoản của máy chủ: không cần khóa API của Anthropic, và khóa mà máy khách gửi không bao giờ được dùng.',
    keywords: ['máy khách', 'khóa API', 'cuộc trò chuyện', 'base URL', 'SDK', 'tương thích'],
    sections: [
      {
        heading: 'Kết nối một máy khách',
        steps: [
          'Khởi động API trên trang **HTTP API**.',
          'Trong máy khách, đặt base URL thành địa chỉ ở mục **Claude API** (ví dụ `http://127.0.0.1:5612`). Giữ nguyên mọi thứ khác.',
          'Gửi yêu cầu như tài liệu Claude API hướng dẫn: `POST /v1/messages` với `model`, `max_tokens` và `messages`.',
        ],
        points: [
          'Một máy chủ của bạn đang gọi Claude API có thể gọi Mother Claude thay thế: đổi base URL của nó; các máy khách của nó không phải thay đổi gì.',
          'Postman: đặt base URL trước `/v1/messages`; có thể giữ các header `anthropic-version` và `x-api-key`.',
          'Các SDK của Anthropic: đưa cho chúng base URL (`base_url` trong Python, `baseURL` trong TypeScript) và một khóa API bất kỳ — hoặc, khi máy chủ có khóa, chính khóa đó.',
          'Truyền luồng (`"stream": true`), công cụ của riêng bạn, hình ảnh, PDF, suy nghĩ và `output_config` hoạt động như trong API.',
        ],
        links: [{ label: 'Mở HTTP API', path: '/http-api' }],
      },
      {
        heading: 'Cuộc trò chuyện',
        points: [
          'Yêu cầu gửi lại lịch sử của một lần trao đổi trước sẽ tiếp tục trong cuộc trò chuyện đó, trong cùng phiên Claude Code — đúng như cách các máy khách gửi toàn bộ lịch sử mỗi lần.',
          'Để chỉ định một cuộc trò chuyện, gửi header `x-conversation-id` (mỗi câu trả lời đều mang nó) hoặc `conversation_id` trong body — hoặc `latest`, để duy trì một cuộc trò chuyện trong thư mục của máy khách: cuộc mà `latest` dùng gần nhất với cùng thiết lập, hoặc một cuộc mới (yêu cầu không có header này là cuộc dùng một lần, `latest` không động đến). Khi đó yêu cầu có thể chỉ mang tin nhắn tiếp theo: cuộc trò chuyện giữ phần còn lại.',
          'Lịch sử khác với lịch sử của cuộc trò chuyện sẽ bắt đầu một nhánh riêng; cùng lịch sử nhưng với lời nhắc hệ thống hoặc công cụ khác sẽ bắt đầu một cuộc trò chuyện mới từ đó.',
          'Mỗi cuộc trò chuyện là một phiên Claude Code: nó hiện trên bảng điều khiển, giữ bản ghi của nó và tiếp tục sau khi Mother Claude khởi động lại.',
        ],
      },
      {
        heading: 'Truy cập và khóa',
        steps: [
          'Ở **Truy cập**, chọn **Truy cập được từ**: **Máy tính này**, **Mạng cục bộ**, hoặc **Mọi nơi** — mọi địa chỉ của máy tính này, kể cả địa chỉ công khai, và các đường hầm như ngrok.',
          'Chọn **Cổng** (với máy chủ khác, ở mục **Quản lý**).',
          'Nhập một **Khóa API**, hoặc nhấn **Tạo** — hoặc để trống nếu không cần xác thực.',
          'Nhấn **Khởi động API**, hoặc **Khởi động lại với cài đặt này**.',
        ],
        points: [
          'Khi có khóa, mọi yêu cầu đều mang nó dưới dạng `x-api-key` hoặc `Authorization: Bearer` — đúng như các SDK của Claude API gửi — kể cả từ máy tính này. Khóa được giữ trong Keychain (Credential Manager trên Windows); trang chỉ hiện vài ký tự cuối của nó.',
          'Khi không có khóa, những ai gọi từ ngoài máy tính này chỉ dùng được Claude API; phần còn lại của HTTP API cần khóa.',
          'Qua ngrok: khi máy chủ truy cập được từ **Mọi nơi**, chạy `ngrok http 5678` (cổng của bạn) và đưa cho các máy khách địa chỉ `https://` của đường hầm.',
          'Tại một địa chỉ công khai, máy chủ dùng HTTP thường: hãy đặt khóa, và nên dùng đường hầm để có HTTPS.',
          'Chỉ ứng dụng máy tính mới mở được một máy chủ ra ngoài máy tính này, hoặc gỡ khóa của một máy chủ đang mở như vậy.',
        ],
      },
      {
        heading: 'Tách riêng các máy khách',
        points: [
          '**Phân biệt máy khách theo** cho mỗi máy khách một thư mục riêng: theo địa chỉ IP, khóa API, `metadata.user_id` hoặc header `X-Client-Id`. Với header, ứng dụng tự chọn thư mục của mình: `X-Client-Id: my-app/<device>/<YYYY-MM-DD>` tách riêng từng ngày của mỗi thiết bị bên trong `my-app`.',
          '**Thư mục của máy khách** cho biết các thư mục đó nằm ở đâu (ví dụ `D:\\claude-api`); để trống thì chúng nằm trong thư mục dữ liệu của Mother Claude. Thư mục mới được chọn trong ứng dụng máy tính.',
          'Mỗi máy khách chỉ thấy và tiếp tục các cuộc trò chuyện của chính nó.',
        ],
      },
      {
        heading: 'Quản lý máy khách và cuộc trò chuyện',
        steps: [
          'Trên trang **HTTP API**, mở một máy khách ở mục **Máy khách và cuộc trò chuyện**.',
          'Đọc một cuộc trò chuyện bằng **Tin nhắn**, hoặc mở phiên của nó.',
          'Chọn các cuộc trò chuyện rồi nhấn **Xóa mục đã chọn**, hoặc nhấn **Xóa toàn bộ dữ liệu của máy khách này…**.',
        ],
        points: [
          'Khi chọn **Cả bản ghi Claude Code của chúng**, các bản ghi cũng bị xóa. Chúng được giữ bảy ngày, nên trang **Dữ liệu** có thể hoàn tác. Việc này cần ứng dụng máy tính.',
          'Một máy khách tự quên một cuộc trò chuyện của nó bằng `DELETE /v1/conversations/{id}`; bản ghi của cuộc trò chuyện vẫn còn cho đến khi bị xóa ở đây.',
          'Để xóa hẳn cả tin nhắn lẫn hình ảnh của nó, đánh dấu **Xóa hẳn cuộc trò chuyện khi ứng dụng của nó xóa** trong phần **Claude API** rồi khởi chạy lại máy chủ. Không giữ lại gì để hoàn tác, nhưng bản sao lưu bạn đã tạo trước đó vẫn còn nó. Chỉ ứng dụng máy tính mới bật được tùy chọn này.',
        ],
      },
      {
        heading: 'Khởi chạy khi Mother Claude mở',
        points: [
          'Chọn **Khởi chạy khi Mother Claude mở** để máy chủ khởi chạy mỗi lần mở ứng dụng, với các thiết lập của lần khởi chạy gần nhất. Chỉ ứng dụng máy tính mới bật được tùy chọn này.',
          'Máy chủ khởi chạy theo cách này không bao giờ mở cho đường hầm.',
        ],
      },
      {
        heading: 'Khác biệt so với Anthropic API',
        points: [
          'Claude Code thêm vài trăm token của riêng nó vào đầu vào; `usage` có tính chúng. Câu trả lời được tính vào gói Claude của bạn, như mọi phiên.',
          '`temperature`, `top_p`, `top_k` và các bậc dịch vụ được chấp nhận nhưng không áp dụng được: header `x-mother-claude-ignored` nêu tên chúng.',
          '`stop_sequences` cắt câu trả lời tại đây, và `tool_choice` yêu cầu mô hình thay vì ép buộc.',
          'Công cụ máy chủ (tìm kiếm web, chạy mã), tin nhắn cuối từ trợ lý (prefill), `container`, `mcp_servers` và mã tệp của Files API bị từ chối bằng lỗi 400 có giải thích. Đặt **Trả lời bởi** thành **Anthropic API** (cần khóa API) để gửi yêu cầu tới chính Anthropic.',
          '`count_tokens` là ước tính (`x-mother-claude-estimate: true`).',
        ],
      },
    ],
  },

  // ─────────────────────────────────────────────────── Troubleshooting
  troubleshooting: {
    id: 'troubleshooting',
    title: 'Khắc phục sự cố',
    icon: 'question',
    group: 'troubleshooting',
    summary: 'Ý nghĩa của các thông báo, và cách xử lý.',
    intro:
      'Tìm thông báo hoặc hiện tượng bạn gặp, rồi xem cách khắc phục. Một số thông báo đến từ máy chủ, Claude Code hoặc tiện ích trình duyệt và luôn hiện bằng tiếng Anh; chúng được giữ nguyên dưới đây.',
    keywords: [
      'lỗi',
      'sự cố',
      'không hoạt động',
      'không chạy',
      'khắc phục',
      'sửa lỗi',
      'không kết nối được',
    ],
    sections: [
      {
        heading: 'Kết nối',
        terms: [
          { term: 'Trực tiếp', text: 'Đã kết nối: cập nhật đến ngay khi có.' },
          {
            term: 'Hạn chế',
            text: 'Không mở được kênh cập nhật trực tiếp, nên ứng dụng tự làm mới vài giây một lần. Thường là vì điện thoại chưa tin chứng chỉ của máy tính: hãy tin cậy chứng chỉ đó, hoặc dùng địa chỉ đường hầm của bạn.',
          },
          {
            term: 'Không kết nối được máy Mac (hoặc máy PC)',
            text: 'Máy tính của bạn đang ngủ hoặc ngoại tuyến, đường hầm đã dừng, hoặc địa chỉ của đường hầm nhanh đã đổi. Hãy giữ máy tính thức khi bạn đi vắng.',
          },
          {
            term: 'Thiết bị này không còn được ghép nối.',
            text: 'Thiết bị đã bị thu hồi trong ứng dụng máy tính, lâu quá không dùng, hoặc dữ liệu lưu trên thiết bị đã bị xóa. Hãy ghép nối lại.',
          },
          {
            term: 'Trang cảnh báo trình duyệt của đường hầm đang chắn đường',
            text: 'Gói miễn phí của ngrok hiện một trang cảnh báo. Hãy mở địa chỉ đó một lần trong trình duyệt của điện thoại, chấp nhận cảnh báo rồi tải lại.',
          },
        ],
      },
      {
        heading: 'Ghép nối',
        terms: [
          {
            term: 'This code is for your home network and cannot be used through a tunnel or proxy.',
            text: 'Mã này chỉ dùng trong mạng nhà bạn. Bạn đã dùng mã **Cùng Wi-Fi** qua dữ liệu di động, đường hầm hoặc Tailscale. Hãy tạo mã **Internet**.',
          },
          {
            term: 'This code was already used by another device.',
            text: 'Mã đã được một thiết bị khác dùng. Hãy từ chối yêu cầu đó và tạo mã mới.',
          },
          {
            term: 'Those digits do not match the ones on the phone.',
            text: 'Các chữ số không khớp. Hãy nhập 4 chữ số mà điện thoại đang hiện. Sau ba lần sai, hãy bắt đầu lại trên điện thoại.',
          },
          {
            term: 'Chưa có URL công khai',
            text: 'Không tìm thấy đường hầm nào. Hãy chạy một trong các lệnh trong **Khởi chạy đường hầm** trên **Điện thoại & thiết bị**, hoặc nhập địa chỉ của đường hầm ở **Hoặc tự nhập**.',
          },
          {
            term: 'Mother Claude không lắng nghe trên mạng cục bộ của bạn.',
            text: 'Máy tính của bạn không có địa chỉ mạng riêng (hoặc ứng dụng được khởi động chỉ cho máy này). Hãy dùng đường hầm, hoặc bật **Lắng nghe cả trên Tailscale**.',
          },
        ],
      },
      {
        heading: 'Tin nhắn và phiên',
        terms: [
          {
            term: 'Tin nhắn chờ “sau bước hiện tại”',
            text: 'Claude đọc tin nhắn khi bước hiện tại kết thúc, trong cùng lượt. **Gửi ngay** để Claude đọc ngay lập tức.',
          },
          {
            term: 'Tin nhắn vẫn “trong hàng đợi”',
            text: 'Phiên (bắt đầu ở nơi khác) chưa tới lệnh gọi công cụ hay cuối lượt, hoặc không có gì đánh thức được nó. Bạn có thể rút tin nhắn khỏi hàng đợi nếu đổi ý. Nếu sau 30 phút vẫn chưa được đọc, tin nhắn bị bỏ và bạn sẽ nhận thông báo.',
          },
          {
            term: 'Phiên bắt đầu trước khi cài plugin Mother Claude',
            text: 'Gõ `/reload-plugins` trong phiên đó, hoặc khởi động lại nó.',
          },
          {
            term: '`session_waiting` (tmux)',
            text: 'Phiên đang hiện một hộp thoại. Hãy trả lời hộp thoại trước, hoặc mở chế độ xem terminal.',
          },
          {
            term: '`session_not_foreground` (tmux)',
            text: 'Claude không phải chương trình đang ở phía trước trong pane đó. Hãy đưa Claude Code trở lại phía trước trong terminal của nó.',
          },
          {
            term: '`session_ended`',
            text: 'Phiên đã kết thúc. Hãy tiếp tục nó ở đây.',
          },
          {
            term: '`untrusted_cwd`',
            text: 'Claude Code chưa từng được mở trong thư mục đó trên máy tính của bạn. Hãy mở Claude Code ở đó một lần, hoặc bắt đầu phiên từ ứng dụng máy tính.',
          },
          {
            term: '`dangerous_blocked`',
            text: 'Thao tác đó cần ứng dụng máy tính, hoặc một thiết bị được phép làm thao tác nguy hiểm trên mạng mà nó đang dùng.',
          },
        ],
      },
      {
        heading: 'Thông báo',
        points: [
          '“Bị chặn trong cài đặt trang web của trình duyệt”: hãy cho phép thông báo cho trang này.',
          'Trên iPhone: thêm Mother Claude vào Màn hình chính và bật thông báo đẩy từ đó.',
          'Trong mạng nhà bạn: hãy tin cậy chứng chỉ của máy tính trước.',
          '**Gửi thử** ở **Cài đặt › Thông báo** sẽ kiểm tra toàn bộ đường đi.',
        ],
      },
      {
        heading: 'Phiên bắt đầu ở nơi khác',
        terms: [
          {
            term: 'Turn on Sessions started elsewhere on the … to approve and message this session from here.',
            text: 'Tài khoản của phiên chưa có plugin Mother Claude. Trong ứng dụng máy tính, nhấn **Cài đặt** ở dòng của tài khoản đó trong **Phiên bắt đầu ở nơi khác**, rồi gõ `/reload-plugins` trong phiên.',
          },
          {
            term: '“Cài đặt” bị mờ',
            text: 'Không tìm thấy lệnh `claude`. Hãy cài Claude Code, hoặc mở ứng dụng từ một shell mà `claude` chạy được.',
          },
          {
            term: 'Phiên trong terminal không có công cụ Mother Claude',
            text: 'Hãy cài plugin Mother Claude cho tài khoản của phiên đó (**Cài đặt** ở dòng của tài khoản trong **Phiên bắt đầu ở nơi khác**), rồi gõ `/reload-plugins`.',
          },
        ],
      },
      {
        heading: 'Tài khoản và đăng nhập',
        terms: [
          {
            term: 'Trình duyệt dừng ở một trang hiện mã',
            text: 'Đó là điều bình thường: hãy dán mã vào **Mã từ trình duyệt** và nhấn **Gửi mã**.',
          },
          {
            term: 'Claude Code không nhận mã đó',
            text: 'Hãy dán toàn bộ mã. Mỗi mã chỉ dùng được một lần; muốn có mã mới, hãy đăng nhập lại.',
          },
          {
            term: 'Đăng nhập nhầm tài khoản Claude',
            text: 'Hãy đăng nhập lại trong cửa sổ Chrome ẩn danh, rồi nhấn **Giữ** trên cảnh báo khi đã đúng tài khoản.',
          },
          {
            term: 'Phiên trong terminal của tài khoản token lại hiện là Mặc định',
            text: 'Hãy cài plugin Mother Claude ở dòng của tài khoản Mặc định (dòng đầu tiên) trong **Phiên bắt đầu ở nơi khác**: phiên của tài khoản token dùng plugin của tài khoản Mặc định. Tài khoản của phiên sẽ hiện sau lệnh gọi công cụ đầu tiên của nó.',
          },
          {
            term: 'Không gỡ bỏ được tài khoản',
            text: 'Các phiên do Mother Claude khởi chạy hoặc API vẫn đang dùng nó. Hãy dừng chúng, hoặc khởi động API bằng tài khoản khác: **Mở HTTP API** đưa bạn tới đó.',
          },
        ],
      },
      {
        heading: 'Bản sao lưu',
        terms: [
          {
            term: 'Mất cụm mật khẩu',
            text: 'Không có cách nào lấy lại: không ai đọc được các bản sao lưu đã tạo bằng cụm mật khẩu đó.',
          },
          {
            term: 'Đổi cụm mật khẩu chưa xong',
            text: 'Nhấn **Đặt lại cụm mật khẩu…** và đặt nó (cụm cũ hoặc cụm mới).',
          },
          {
            term: 'Kéo về hoặc khôi phục từ iCloud bị chờ hoặc thất bại',
            text: 'Nhấp chuột phải vào thư mục sao lưu và chọn **Keep Downloaded** (luôn giữ bản tải về).',
          },
          {
            term: 'Phiên từ máy tính kia không nằm đúng dự án',
            text: 'Hãy thêm một cặp thư mục, rồi kéo về lại.',
          },
          {
            term: 'Cả hai máy tính cùng thay đổi một phiên',
            text: 'Cả hai bản đều được giữ. Dùng **Sao lưu buộc…** hoặc tùy chọn buộc trong **Kéo về…** để chọn bản nào được ưu tiên.',
          },
        ],
      },
      {
        heading: 'Tiện ích trình duyệt',
        terms: [
          {
            term: 'Mother Claude is not reachable',
            text: 'Không kết nối được Mother Claude. Hãy kiểm tra xem ứng dụng có đang chạy không. Trên trang tùy chọn của tiện ích, **Address** phải là `127.0.0.1` và **Port** là `6725`; rồi nhấn **Save and reconnect**.',
          },
          {
            term: 'The code is not right, or has expired',
            text: 'Mã sai hoặc đã hết hạn. Hãy hiện một mã mới và nhập đủ 8 ký tự.',
          },
          {
            term: 'The user pressed Stop',
            text: 'Phiên đã bị dừng. Nhấn **Resume** trong bảng bên (hoặc **Tiếp tục** trong ứng dụng), hoặc chờ một phút.',
          },
          {
            term: 'Nobody approved …',
            text: 'Không ai cho phép kịp. Hãy trả lời sớm hơn, hoặc thêm một quyền cho phép lâu dài.',
          },
          {
            term: 'Another connection took over',
            text: 'Một kết nối khác đã giành quyền. Nhấn **Reconnect now** trên trang tùy chọn của tiện ích.',
          },
        ],
      },
      {
        heading: 'HTTP API và công cụ',
        terms: [
          {
            term: '`bridge_not_started`',
            text: 'Mở **HTTP API** và nhấn **Khởi động API**.',
          },
          {
            term: 'Not logged in · Please run /login',
            text: 'Claude Code chưa đăng nhập. Hãy đăng nhập lại bằng `claude auth login` trong terminal.',
          },
          {
            term: 'Lượt bị treo, không có sự kiện nào',
            text: 'Claude đang chờ một yêu cầu duyệt: hãy trả lời thẻ yêu cầu đó.',
          },
          {
            term: '`ECONNREFUSED` với công cụ Mother Claude',
            text: 'Mother Claude chưa chạy khi phiên bắt đầu. Hãy mở ứng dụng, rồi kết nối lại trong `/mcp` hoặc khởi động lại phiên.',
          },
          {
            term: '`mcp_disabled`',
            text: 'Bật lại **Cấp công cụ của Mother Claude cho các phiên** trong **Cài đặt › Công cụ cho Claude Code**.',
          },
        ],
      },
    ],
  },
};
